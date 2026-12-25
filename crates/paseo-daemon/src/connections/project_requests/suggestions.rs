//! Folders that the user could add as projects, because agents worked there before.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use futures_util::stream;
use indexmap::IndexMap;
use jiff::{SignedDuration, Timestamp};
use paseo_core::agents::Earlier;
use paseo_core::workspaces::Checkout;
use paseo_protocol::{
    ProjectSuggestion, ProjectSuggestionsRequest, ProjectSuggestionsResponse,
    ProjectSuggestionsResponsePayload, ProjectSuggestionsResponsePayloadProviderErrorsItem,
    SessionOutboundMessage as Answer,
};

use crate::adapters::files::real_path;
use crate::adapters::git;
use crate::connections::Daemon;
use crate::connections::import_requests::is_title_question;

/// Older conversations do not count if the client does not say since when.
const RECENT: SignedDuration = SignedDuration::from_hours(30 * 24);
/// Suggestions if the client does not say how many.
const MANY: usize = 20;
/// Folders to be read at the same time.
const AT_ONCE: usize = 8;

#[derive(Debug, thiserror::Error)]
#[error("Invalid since timestamp: {0}")]
pub struct SuggestError(String);

/// A folder where agents worked.
#[derive(Default)]
struct Place {
    path: String,
    sessions: i64,
    providers: BTreeSet<String>,
    last: String,
}

pub async fn suggest(
    daemon: &Daemon,
    request: ProjectSuggestionsRequest,
) -> Result<Answer, SuggestError> {
    let since = match request.since.filter(|since| !since.is_empty()) {
        None => Timestamp::now() - RECENT,
        Some(since) => since.parse().map_err(|_| SuggestError(since))?,
    };
    let since = format!("{since:.3}");
    let providers = request.providers.as_deref();
    let mut found = daemon.agents.conversations(providers).await;
    found
        .sessions
        .retain(|(_, session)| session.changed_at >= since && !is_title_question(session));
    let limit = request.limit.and_then(|limit| usize::try_from(limit).ok());
    let mut places = places(daemon, found.sessions).await;
    places.sort_by(|a, b| b.last.cmp(&a.last));
    places.truncate(limit.unwrap_or(MANY));
    let errors = found.errors.into_iter();
    let errors =
        errors.map(
            |(provider, message)| ProjectSuggestionsResponsePayloadProviderErrorsItem {
                provider,
                message,
            },
        );
    Ok(Answer::ProjectSuggestionsResponse(Box::new(
        ProjectSuggestionsResponse {
            r#type: Default::default(),
            payload: ProjectSuggestionsResponsePayload {
                request_id: request.request_id,
                suggestions: places.into_iter().map(suggestion).collect(),
                provider_errors: errors.collect(),
            },
        },
    )))
}

fn suggestion(place: Place) -> ProjectSuggestion {
    let name = Path::new(&place.path).file_name();
    ProjectSuggestion {
        display_name: name.map_or_else(
            || place.path.clone(),
            |name| name.to_string_lossy().into_owned(),
        ),
        root_path: place.path,
        session_count: place.sessions,
        provider_ids: place.providers.into_iter().collect(),
        last_activity_at: place.last,
    }
}

/// Conversations in one repository count together, wherever in it or in its worktrees they were.
/// Leaves out what is a project already.
async fn places(daemon: &Daemon, sessions: Vec<(String, Earlier)>) -> Vec<Place> {
    let workspaces = &daemon.workspaces;
    let made = workspaces.home().join("worktrees");
    let folder = |session: &Earlier| workspaces.absolute(&session.cwd);
    let folders: HashSet<_> = sessions.iter().map(|(_, one)| folder(one)).collect();
    let roots = stream::iter(folders).map(|folder| {
        let made = &made;
        async move {
            let root = root(&folder, made).await;
            (folder, root)
        }
    });
    let roots: HashMap<_, _> = roots.buffer_unordered(AT_ONCE).collect().await;

    let projects = workspaces.projects().await;
    let mut known: HashSet<_> = projects
        .iter()
        .map(|one| real_path(&one.root_path))
        .collect();
    known.extend([real_path(&workspaces.absolute("~")), "/".into()]);
    let mut places: IndexMap<String, Place> = IndexMap::new();
    for (provider, session) in sessions {
        let Some(Some(root)) = roots.get(&folder(&session)) else {
            continue;
        };
        let real = real_path(root);
        if known.contains(&real) {
            continue;
        }
        let place = places.entry(real).or_insert_with(|| Place {
            path: root.clone(),
            ..Place::default()
        });
        place.sessions += 1;
        place.providers.insert(provider);
        place.last = session.changed_at.max(std::mem::take(&mut place.last));
    }
    places.into_values().collect()
}

/// The folder of the project that a conversation there would belong to. `None` if it is gone. In
/// `made` are the worktrees that Paseo made.
async fn root(folder: &str, made: &Path) -> Option<String> {
    let is_folder = async |path: &str| {
        let found = tokio::fs::metadata(path).await;
        found.is_ok_and(|found| found.is_dir())
    };
    if !is_folder(folder).await {
        return None;
    }
    let checkout = git::checkout(folder, made).await.ok()?;
    if let Checkout::Git {
        root, main_root, ..
    } = checkout
    {
        let root = main_root.unwrap_or(root);
        return (root == folder || is_folder(&root).await).then_some(root);
    }
    // A worktree that Git forgot still tells where its repository is.
    let main = former_main(folder).await;
    if let Some(main) = main
        && is_folder(&main).await
    {
        return Some(main);
    }
    (!Path::new(folder).starts_with(made)).then(|| folder.to_owned())
}

/// The first folder of the repository that this one was a worktree of.
async fn former_main(folder: &str) -> Option<String> {
    let pointer = tokio::fs::read_to_string(Path::new(folder).join(".git"));
    let pointer = pointer.await.ok()?;
    let mut lines = pointer.lines();
    let place = lines.find_map(|line| line.strip_prefix("gitdir:"))?;
    let place = Path::new(place.trim());
    let [_, worktrees, git, main] = place.ancestors().take(4).collect::<Vec<_>>()[..] else {
        return None;
    };
    let fits = worktrees.ends_with("worktrees") && git.ends_with(".git");
    let main: PathBuf = Path::new(folder).join(main);
    fits.then(|| main.to_string_lossy().into_owned())
}
