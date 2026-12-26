//! What a row tells of a workspace.

use std::collections::BTreeSet;

use paseo_client::chat::Time;
use paseo_protocol::{
    CreationSnapshotWorkspace, CreationSnapshotWorkspaceWorkspaceKind, WorkspaceScriptHealth,
    WorkspaceScriptLifecycle, WorkspaceScriptPayload, WorkspaceScriptPayloadType,
};

use crate::actions::Abilities;
use crate::activity::Activity;
use crate::change::ChangeRequest;
use crate::key::{ProjectKey, WorkspaceKey};
use crate::labels::{Label, LabelKey, LabelName};
use crate::project::Host;
use crate::state::State;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub key: WorkspaceKey,
    /// `None`, with its name, if it belongs to no project.
    pub project: Option<ProjectKey>,
    pub project_name: Option<String>,
    pub name: String,
    /// The one that the user gave it. Its name is the same then.
    pub title: Option<String>,
    pub folder: Option<String>,
    /// Its folder in few words.
    pub folder_label: Option<String>,
    /// The folder, or that of its project, if this machine can show it.
    pub near_folder: Option<String>,
    /// What its daemon is called.
    pub host_name: String,
    /// How many lines are new and gone since the last commit.
    pub diff: Option<(u64, u64)>,
    pub kind: Kind,
    pub branch: Option<String>,
    pub state: State,
    /// Since when it is in this state.
    pub since: Option<Time>,
    /// How much its agents wait for.
    pub waits_for: i64,
    pub heartbeats: i64,
    pub change: Option<ChangeRequest>,
    pub service: Option<Service>,
    /// In the order in which it got them.
    pub labels: Vec<Label>,
    /// Of all that the daemon says it has, also those without a color.
    pub(crate) label_keys: BTreeSet<LabelKey>,
    pub is_archiving: bool,
    pub(crate) can: Abilities,
    pub(crate) is_background: bool,
    /// Since when the daemon has it in its state, whatever its agents do.
    pub(crate) entered: Option<Time>,
    pub(crate) created: Option<Time>,
    pub(crate) last_prompt: Option<Time>,
    /// As the daemon writes it.
    pub(crate) pinned: Option<String>,
}

/// What stands above an open workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub title: String,
    /// The name of its project.
    pub project: Option<String>,
    /// The path of its folder.
    pub folder: Option<String>,
    pub branch: Option<String>,
}

impl Heading {
    pub fn of(said: &CreationSnapshotWorkspace) -> Self {
        Self {
            title: said.name.clone(),
            project: project_name(said),
            folder: said.workspace_directory.clone(),
            branch: branch(said),
        }
    }

    /// The project does not only repeat the title.
    pub fn is_project_news(&self) -> bool {
        let plain = |text: &str| text.trim().to_lowercase();
        let title = plain(&self.title);
        let project = self.project.as_deref().map(plain);
        project.is_some_and(|project| project.is_empty() || project != title)
    }
}

/// The one that is checked out, if there is one.
pub(crate) fn branch(said: &CreationSnapshotWorkspace) -> Option<String> {
    let git = said.git_runtime.as_ref().and_then(Option::as_ref);
    let branch = git
        .and_then(|git| git.current_branch.clone())
        .unwrap_or_else(|| said.branch.clone().flatten())?;
    let branch = branch.trim();
    (!branch.is_empty() && branch != "HEAD").then(|| branch.to_owned())
}

pub(crate) fn change(said: &CreationSnapshotWorkspace) -> Option<ChangeRequest> {
    let runtime = said.github_runtime.as_ref()?.as_ref()?;
    ChangeRequest::read(
        runtime.pull_request.as_ref()?.as_ref()?,
        said.forge.as_deref(),
    )
}

pub(crate) fn project_name(said: &CreationSnapshotWorkspace) -> Option<String> {
    let id = said.project_id.as_deref()?;
    let own = said.project_custom_name.clone().flatten();
    let name = own.or_else(|| said.project_display_name.clone());
    Some(name.unwrap_or_else(|| name_from_id(id).into()))
}

/// What its folder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    /// The user's own copy of a repository.
    LocalCheckout,
    /// A copy that was made beside it with `git worktree`.
    Worktree,
}

impl From<CreationSnapshotWorkspaceWorkspaceKind> for Kind {
    fn from(said: CreationSnapshotWorkspaceWorkspaceKind) -> Self {
        use CreationSnapshotWorkspaceWorkspaceKind as Said;
        match said {
            Said::LocalCheckout => Self::LocalCheckout,
            Said::Worktree => Self::Worktree,
            Said::Directory | Said::Checkout => Self::Folder,
        }
    }
}

/// A program of the workspace that others can reach, such as a web server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    pub is_healthy: bool,
}

impl Workspace {
    pub(crate) fn new(
        said: &CreationSnapshotWorkspace,
        host: &Host<'_>,
        project: Option<ProjectKey>,
        activity: Option<&Activity>,
    ) -> Self {
        let time = |time: Option<&str>| time.and_then(Time::parse);
        let flat = |text: &Option<Option<String>>| text.clone().flatten();
        let (state, since) = match (State::from(&said.status), activity) {
            (State::Done, Some(activity)) if activity.state != State::Done => {
                (activity.state, activity.since)
            }
            (state, _) => (state, time(flat(&said.status_entered_at).as_deref())),
        };
        Self {
            key: WorkspaceKey {
                host: host.id.clone(),
                id: said.id.clone(),
            },
            project,
            project_name: project_name(said),
            name: said.name.clone(),
            title: flat(&said.title),
            folder: said
                .workspace_directory
                .clone()
                .filter(|folder| !folder.trim().is_empty()),
            near_folder: said
                .workspace_directory
                .as_ref()
                .or(said.project_root_path.as_ref())
                .and_then(|folder| host.near_folder(folder)),
            folder_label: said
                .worktree_slug
                .clone()
                .or_else(|| said.workspace_directory.as_deref().map(from_home))
                .filter(|label| !label.is_empty()),
            host_name: host.name.into(),
            diff: said
                .diff_stat
                .as_ref()
                .and_then(Option::as_ref)
                .map(|diff| {
                    let count = |number: &paseo_protocol::Number| number.0.max(0.) as u64;
                    (count(&diff.additions), count(&diff.deletions))
                }),
            kind: said.workspace_kind.into(),
            branch: branch(said),
            state,
            since,
            waits_for: said.waiting_on.unwrap_or_default(),
            heartbeats: said.heartbeat_count.unwrap_or_default(),
            change: change(said),
            service: Service::of(said.scripts.as_deref().unwrap_or_default()),
            labels: host
                .labels
                .named(said.labels.as_deref().unwrap_or_default()),
            label_keys: said
                .labels
                .iter()
                .flatten()
                .filter_map(|name| Some(LabelName::new(name)?.key()))
                .collect(),
            is_archiving: flat(&said.archiving_at).is_some() || host.archiving.contains(&said.id),
            can: host.can,
            is_background: said.background == Some(true),
            entered: time(flat(&said.status_entered_at).as_deref()),
            created: time(said.created_at.as_deref()),
            last_prompt: time(flat(&said.last_user_message_at).as_deref()),
            pinned: flat(&said.pinned_at).filter(|time| !time.is_empty()),
        }
    }
}

impl Workspace {
    /// A workspace of this daemon, whether the list shows it or not.
    pub fn find(host: &Host<'_>, key: &WorkspaceKey) -> Option<Self> {
        let told = host.told.as_ref().filter(|_| key.host == *host.id)?;
        let said = told.workspaces.iter().find(|said| said.id == key.id)?;
        Some(Self::new(said, host, None, None))
    }

    /// Whether the user pinned it. `None` if its daemon has no pins.
    pub fn is_pinned(&self) -> Option<bool> {
        self.can.pins.then_some(self.pinned.is_some())
    }

    /// What a person begins with who gives it another title.
    pub fn own_title(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }
}

impl Service {
    /// There is room for one. One that has a problem goes before the others.
    fn of(scripts: &[WorkspaceScriptPayload]) -> Option<Self> {
        let mut running = scripts
            .iter()
            .filter(|script| {
                script.lifecycle == WorkspaceScriptLifecycle::Running
                    && script.r#type != Some(WorkspaceScriptPayloadType::Script)
            })
            .map(|script| Self {
                name: script.script_name.clone(),
                is_healthy: script.health != Some(WorkspaceScriptHealth::Unhealthy),
            });
        let first = running.next()?;
        if !first.is_healthy {
            return Some(first);
        }
        Some(running.find(|other| !other.is_healthy).unwrap_or(first))
    }
}

/// The folder of a person is `~`, whoever it is.
fn from_home(path: &str) -> String {
    let homes = ["/Users/", "/home/"];
    let rest = homes.iter().find_map(|home| path.strip_prefix(home));
    match rest.filter(|rest| !rest.is_empty() && !rest.starts_with('/')) {
        Some(rest) => format!("~{}", rest.find('/').map_or("", |at| &rest[at..])),
        None => path.into(),
    }
}

/// What a project is called that has no name.
fn name_from_id(id: &str) -> &str {
    let last = || id.split(['\\', '/']).rfind(|part| !part.is_empty());
    let name = match id.strip_prefix("remote:github.com/") {
        Some(name) => Some(name).filter(|name| !name.is_empty()),
        None => last(),
    };
    name.unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_of_a_person_is_short() {
        for (path, label) in [
            ("/home/user/a/b", "~/a/b"),
            ("/Users/user", "~"),
            ("/home/", "/home/"),
            ("/src/home/user", "/src/home/user"),
        ] {
            assert_eq!(from_home(path), label);
        }
    }

    #[test]
    fn a_project_that_repeats_the_title_is_no_news() {
        for (title, project, is_news) in [
            ("main", Some("repo"), true),
            ("Repo ", Some("repo"), false),
            ("main", None, false),
            ("", Some(""), true),
        ] {
            let heading = Heading {
                title: title.into(),
                project: project.map(Into::into),
                folder: None,
                branch: None,
            };
            assert_eq!(heading.is_project_news(), is_news, "{title:?} {project:?}");
        }
    }
}
