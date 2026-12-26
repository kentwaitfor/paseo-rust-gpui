//! Answers to requests that show one workspace, put workspaces away, remove projects, and mark what happened in a
//! workspace as seen or not.

use std::path::Path;
use std::sync::Arc;

use indexmap::IndexMap;
use paseo_core::agents::{Agent, Reason, Visibility, patch};
use paseo_core::git::Urgency;
use paseo_core::workspaces::Workspace;
use paseo_protocol::{
    ArchiveWorkspaceRequest, ArchiveWorkspaceResponseMessage,
    ArchiveWorkspaceResponseMessagePayload,
    ArchiveWorkspaceResponseMessagePayloadDirectoryLeftBehind as LeftBehind,
    FetchWorkspaceRequestMessage, FetchWorkspaceResponseMessage,
    FetchWorkspaceResponseMessagePayload, ProjectRemoveBlockedWorkspace, ProjectRemoveRequest,
    ProjectRemoveResponse, ProjectRemoveResponsePayload, SessionOutboundMessage as Answer,
    WorkspaceArchiveInspectRequest, WorkspaceArchiveInspectResponse,
    WorkspaceArchiveInspectResponsePayload, WorkspaceArchiveInspectResponsePayloadResultsItem,
    WorkspaceArchiveWarning, WorkspaceArchiveWarningParamsValue, WorkspaceClearAttentionRequest,
    WorkspaceClearAttentionRequestWorkspaceId as Asked, WorkspaceClearAttentionResponse,
    WorkspaceClearAttentionResponsePayload, WorkspaceClearAttentionResponsePayloadResultsItem,
    WorkspaceClearAttentionResponsePayloadWorkspaceId as Answered, WorkspaceMarkUnreadRequest,
    WorkspaceMarkUnreadResponse, WorkspaceMarkUnreadResponsePayload,
    WorkspaceMetadataUpdateRequest, WorkspaceMetadataUpdateResponse,
    WorkspaceMetadataUpdateResponsePayload, WorkspacePinSetRequest, WorkspacePinSetResponse,
    WorkspacePinSetResponsePayload, WorkspaceTitleSetRequest, WorkspaceTitleSetResponse,
    WorkspaceTitleSetResponsePayload,
};

use super::Daemon;
use super::clearing::{self, Lost, Stopped};
use super::lanes::{Cancel, Ended, Return};
use super::outbox::Outbox;
use crate::adapters::git;
use crate::agents::now;
use crate::workspaces::Cleared;

#[derive(Debug, thiserror::Error)]
enum ArchiveError {
    #[error("Workspace not found: {0}")]
    Unknown(String),
    #[error("Workspace is already archived")]
    Away,
    #[error("Couldn't delete {path}: {reason}. The project was kept.")]
    Left { path: String, reason: String },
    #[error("{0}")]
    Save(#[from] std::io::Error),
    /// Something changed after everybody was asked.
    #[error("{}", summary(.1).unwrap_or_default())]
    Blocked(String, Vec<WorkspaceArchiveWarning>),
    #[error("{UNDONE}")]
    Undone,
    #[error("{0}")]
    Other(String),
}

/// One workspace, as in the list. `null` if it is unknown or archived.
pub async fn fetch(
    daemon: &Daemon,
    request: FetchWorkspaceRequestMessage,
    outbox: &Outbox,
) -> Answer {
    let id = request.workspace_id.trim();
    let (workspace, error) = match id {
        "" => (None, Some("workspaceId is required".into())),
        id => {
            let lists = &daemon.lists;
            let (workspace, _) = lists.workspace(daemon, id, &outbox.session.standings).await;
            (workspace, None)
        }
    };
    let payload = FetchWorkspaceResponseMessagePayload {
        request_id: request.request_id,
        workspace,
        error,
    };
    Answer::FetchWorkspaceResponse(Box::new(FetchWorkspaceResponseMessage {
        r#type: Default::default(),
        payload,
    }))
}

pub async fn archive(
    daemon: &Arc<Daemon>,
    request: ArchiveWorkspaceRequest,
    outbox: &Outbox,
) -> Answer {
    let id = request.workspace_id;
    let force = request.force == Some(true);
    let ended = put_away(daemon, &id, force, Warn::of(outbox), By::client(outbox)).await;
    let mut warnings = vec![];
    let mut canceled = None;
    let (archived_at, cleared, error) = match ended {
        Ended::Away(Put::Away { at, cleared, .. }) => (Some(at), cleared, None),
        Ended::Away(Put::Blocked(found)) => {
            warnings = found;
            (None, None, summary(&warnings))
        }
        Ended::Canceled(_) => {
            canceled = Some(true);
            (None, None, Some(UNDONE.into()))
        }
        Ended::Failed(error) => {
            tracing::error!(%error, workspace = id, "a workspace was not archived");
            (None, None, Some(error))
        }
    };
    let left = match &cleared {
        Some((path, Cleared::Left(reason))) => Some(LeftBehind {
            path: path.clone(),
            reason: reason.clone(),
        }),
        _ => None,
    };
    let gone = matches!(cleared, Some((_, Cleared::Gone)));
    let payload = ArchiveWorkspaceResponseMessagePayload {
        request_id: request.request_id,
        workspace_id: id,
        removed_directory: archived_at.is_some().then_some(gone),
        archived_at,
        error,
        directory_left_behind: left,
        canceled,
        warnings: Some(warnings).filter(|warnings| !warnings.is_empty()),
    };
    Answer::ArchiveWorkspaceResponse(Box::new(ArchiveWorkspaceResponseMessage {
        r#type: Default::default(),
        payload,
    }))
}

pub const UNDONE: &str = "Workspace archive was undone";

/// What became of a workspace that somebody archives.
#[derive(Clone)]
pub enum Put {
    Away {
        at: String,
        /// The agents that were archived with it.
        agents: Vec<String>,
        /// The folder that was made for it, and what became of that.
        cleared: Option<(String, Cleared)>,
    },
    /// Nothing happened, because the user should know this first.
    Blocked(Vec<WorkspaceArchiveWarning>),
}

/// Whether something can stop a workspace from being archived.
#[derive(Clone)]
pub enum Warn {
    /// For a client that does not know about warnings.
    Never,
    /// Everything that is lost, but not that this agent still works.
    Except(Option<String>),
}

impl Warn {
    pub fn of(outbox: &Outbox) -> Self {
        match outbox.form.warnings {
            true => Self::Except(None),
            false => Self::Never,
        }
    }
}

/// Who wants a workspace to be archived.
#[derive(Debug, Clone)]
pub enum By {
    /// The client with this session.
    Client(String),
    Agent,
    /// Its pull request, which has this address, was merged.
    Merge(String),
}

impl By {
    pub fn client(outbox: &Outbox) -> Self {
        Self::Client(outbox.session.id.clone())
    }

    /// Nothing if no client asks for it.
    fn session(&self) -> &str {
        match self {
            Self::Client(session) => session,
            Self::Agent | Self::Merge(_) => "",
        }
    }

    fn merged(&self) -> Option<&str> {
        match self {
            Self::Merge(url) => Some(url),
            Self::Client(_) | Self::Agent => None,
        }
    }
}

/// Archives a workspace and everything that works in it, when its turn comes. `force` also deletes
/// the files in a folder that was made for it, and there is no warning then.
pub fn put_away(
    daemon: &Arc<Daemon>,
    id: &str,
    force: bool,
    warn: Warn,
    by: By,
) -> impl Future<Output = Ended<Put>> + Send + 'static {
    let (daemon_, id_) = (Arc::clone(daemon), id.to_owned());
    daemon.lanes.leave(id, force, move |cancel| async move {
        // Nobody makes the same worktree again meanwhile.
        let found = daemon_.workspaces.find(&id_).await;
        let _turn = match &found {
            Some(found) => Some(daemon_.workspaces.turn(&found.workspace).await),
            None => None,
        };
        if let Warn::Except(agent) = warn
            && !force
        {
            let leaving = std::slice::from_ref(&id_);
            let warnings = warnings_for(&daemon_, &id_, leaving, agent.as_deref()).await;
            if !warnings.is_empty() {
                return Ended::Away(Put::Blocked(warnings));
            }
        }
        let work = Box::pin(put_away_now(&daemon_, &id_, force, &by, &cancel));
        git::with_urgency(Urgency::High, work)
            .await
            .unwrap_or_else(|error| Ended::Failed(error.to_string()))
    })
}

async fn put_away_now(
    daemon: &Daemon,
    id: &str,
    force: bool,
    by: &By,
    cancel: &Cancel,
) -> Result<Ended<Put>, ArchiveError> {
    let entry = daemon.workspaces.find(id).await;
    let entry = entry.ok_or_else(|| ArchiveError::Unknown(id.into()))?;
    let workspace = &entry.workspace;
    if let Some(at) = &workspace.archived_at {
        // Its folder can still be there from the last time.
        return clear_files(daemon, workspace, at, vec![], force, cancel).await;
    }
    let at = now();
    if cancel.is_wanted() {
        return Ok(Ended::Canceled(at));
    }
    daemon.workspaces.setups.stop(id).await;
    let ids = [id.to_owned()];
    daemon.workspaces.show_archiving(&ids, Some(&at));
    let ended = match put_record_away(daemon, id, &at, by, cancel).await {
        Ok(Some(agents)) => clear_files(daemon, workspace, &at, agents, force, cancel).await,
        Ok(None) => Ok(Ended::Canceled(at)),
        Err(error) => Err(error.into()),
    };
    daemon.workspaces.show_archiving(&ids, None);
    ended
}

/// Archives everything about a workspace but its files, and returns its agents. `None` if somebody wanted it back
/// in time.
pub async fn put_record_away(
    daemon: &Daemon,
    id: &str,
    at: &str,
    by: &By,
    cancel: &Cancel,
) -> std::io::Result<Option<Vec<String>>> {
    let (agents, ()) = tokio::join!(
        daemon.agents.archive_all(id, at),
        daemon.terminals.end_all_of(id, by.session()),
    );
    if cancel.is_wanted() {
        return Ok(None);
    }
    daemon.workspaces.archive(id, at, by.merged()).await?;
    daemon.scripts.put_away(id);
    Ok(Some(agents))
}

/// Clears away the files of a workspace that is archived since `at`.
async fn clear_files(
    daemon: &Daemon,
    workspace: &Workspace,
    at: &str,
    agents: Vec<String>,
    force: bool,
    cancel: &Cancel,
) -> Result<Ended<Put>, ArchiveError> {
    match clearing::clear(daemon, workspace, force, cancel).await {
        Ok(cleared) => Ok(Ended::Away(Put::Away {
            at: at.to_owned(),
            agents,
            cleared,
        })),
        Err(Stopped::Canceled) => Ok(Ended::Canceled(at.to_owned())),
        Err(Stopped::Failed(why)) => Err(ArchiveError::Other(why)),
    }
}

/// What the user should know before a workspace is archived, maybe with others that are `leaving`.
async fn warnings_for(
    daemon: &Daemon,
    id: &str,
    leaving: &[String],
    except: Option<&str>,
) -> Vec<WorkspaceArchiveWarning> {
    let lost = match daemon.workspaces.find(id).await {
        Some(entry) => clearing::loss(daemon, &entry.workspace, leaving).await,
        None => Lost::Nothing,
    };
    warnings_about(daemon, &[id.to_owned()], lost, except).await
}

/// What the user should know before these workspaces are archived, if so much is lost with them. It is fine if the
/// agent `except` still works.
pub async fn warnings_about(
    daemon: &Daemon,
    ids: &[String],
    lost: Lost,
    except: Option<&str>,
) -> Vec<WorkspaceArchiveWarning> {
    let agents = daemon.agents.all(false).await.into_iter();
    let here = agents.filter(|agent| {
        let workspace = agent.workspace_id.as_ref();
        workspace.is_some_and(|workspace| ids.contains(workspace))
    });
    let running = match here
        .filter(|agent| agent.works() && Some(&*agent.id) != except)
        .count()
    {
        0 => None,
        1 => Some((
            1,
            "1 agent is still running and will be stopped.".to_owned(),
        )),
        count => {
            let message = format!("{count} agents are still running and will be stopped.");
            Some((count, message))
        }
    };
    let warning = |code: &str, message: String, params: &[(&str, usize)]| WorkspaceArchiveWarning {
        message,
        code: Some(code.into()),
        params: (!params.is_empty()).then(|| {
            let params = params.iter().map(|&(name, count)| {
                let count = u32::try_from(count).unwrap_or(u32::MAX);
                let count = WorkspaceArchiveWarningParamsValue::Number(f64::from(count).into());
                (name.to_owned(), count)
            });
            params.collect::<IndexMap<_, _>>()
        }),
        plugin: None,
    };
    let running =
        running.map(|(count, message)| warning("agents.running", message, &[("count", count)]));
    let files = match lost {
        Lost::Nothing => None,
        Lost::Items(count) => {
            let what = if count == 1 { "item" } else { "items" };
            let message = format!(
                "This workspace's folder contains {count} {what} that will be permanently deleted."
            );
            Some(warning(
                "directory.not_empty",
                message,
                &[("entries", count)],
            ))
        }
        Lost::Changes(loss) => {
            let what = if loss.files == 1 {
                "file has"
            } else {
                "files have"
            };
            let message = format!(
                "{} {what} uncommitted changes that will be deleted.",
                loss.files
            );
            let params = [
                ("files", loss.files),
                ("additions", loss.additions),
                ("deletions", loss.deletions),
            ];
            Some(warning("worktree.uncommitted_changes", message, &params))
        }
        Lost::Unknown(error) => Some(warning("check_failed", error.to_string(), &[])),
    };
    running.into_iter().chain(files).collect()
}

/// One line for a client that shows only that. `None` if there is nothing to warn about.
pub fn summary(warnings: &[WorkspaceArchiveWarning]) -> Option<String> {
    let (first, more) = warnings.split_first()?;
    let first = &first.message;
    Some(match more.len() {
        0 => first.clone(),
        1 => format!("{first} (+1 more warning)"),
        more => format!("{first} (+{more} more warnings)"),
    })
}

pub async fn inspect(daemon: &Daemon, request: WorkspaceArchiveInspectRequest) -> Answer {
    let mut results = vec![];
    let leaving = request.workspace_ids.clone();
    for id in request.workspace_ids {
        // One that comes back as soon as it is away can be archived again.
        let queued = daemon.lanes.returned(&id).await == Return::Queued;
        let error = match daemon.workspaces.find(&id).await {
            None => Some(ArchiveError::Unknown(id.clone())),
            Some(entry) if !entry.active && !queued => Some(ArchiveError::Away),
            Some(_) => None,
        };
        let warnings = match error {
            None => warnings_for(daemon, &id, &leaving, None).await,
            Some(_) => vec![],
        };
        results.push(WorkspaceArchiveInspectResponsePayloadResultsItem {
            workspace_id: id,
            warnings,
            error: error.map(|error| error.to_string()),
        });
    }
    Answer::WorkspaceArchiveInspectResponse(Box::new(WorkspaceArchiveInspectResponse {
        r#type: Default::default(),
        payload: WorkspaceArchiveInspectResponsePayload {
            request_id: request.request_id,
            results,
            error: None,
        },
    }))
}

pub async fn remove_project(
    daemon: &Arc<Daemon>,
    request: ProjectRemoveRequest,
    outbox: &Outbox,
) -> Answer {
    let id = request.project_id;
    let workspaces = daemon.workspaces.of_project(&id).await;
    let mut blocked = vec![];
    if outbox.form.warnings && request.force != Some(true) {
        let leaving: Vec<_> = workspaces
            .iter()
            .map(|one| one.workspace_id.clone())
            .collect();
        for workspace in &workspaces {
            let warnings = warnings_for(daemon, &workspace.workspace_id, &leaving, None).await;
            if !warnings.is_empty() {
                blocked.push(ProjectRemoveBlockedWorkspace {
                    workspace_id: workspace.workspace_id.clone(),
                    warnings,
                });
            }
        }
    }
    let all = blocked.iter().flat_map(|one| one.warnings.clone());
    let mut removed = vec![];
    let error = match summary(&all.collect::<Vec<_>>()) {
        Some(blocked) => Some(blocked),
        None => {
            let force = request.force == Some(true);
            let error = clear(daemon, &id, &workspaces, force, &mut removed, outbox).await;
            let error = error.err();
            if let Some(error) = &error
                && !matches!(error, ArchiveError::Left { .. } | ArchiveError::Blocked(..))
            {
                tracing::error!(%error, project = id, "a project was not removed");
                let error = format!("Failed to remove project: {error}");
                outbox.log(&error).await;
            }
            let text = error.as_ref().map(ToString::to_string);
            if let Some(ArchiveError::Blocked(workspace_id, warnings)) = error {
                blocked.push(ProjectRemoveBlockedWorkspace {
                    workspace_id,
                    warnings,
                });
            }
            text
        }
    };
    let payload = ProjectRemoveResponsePayload {
        request_id: request.request_id,
        project_id: id,
        accepted: error.is_none(),
        removed_workspace_ids: Some(removed),
        error,
        blocked: Some(blocked).filter(|blocked| !blocked.is_empty()),
    };
    Answer::ProjectRemoveResponse(Box::new(ProjectRemoveResponse {
        r#type: Default::default(),
        payload,
    }))
}

/// Puts the workspaces of a project away, and then forgets it. `removed` has those that are away,
/// also after an error.
async fn clear(
    daemon: &Arc<Daemon>,
    id: &str,
    workspaces: &[Workspace],
    force: bool,
    removed: &mut Vec<String>,
    outbox: &Outbox,
) -> Result<(), ArchiveError> {
    let by = By::client(outbox);
    let mut ordered: Vec<_> = workspaces.iter().collect();
    if outbox.form.warnings {
        // What is inside another folder goes first.
        ordered.sort_by_key(|one| {
            let depth = Path::new(&one.cwd).components().count();
            std::cmp::Reverse((depth, one.cwd.len()))
        });
    }
    for workspace in ordered {
        let id = &workspace.workspace_id;
        if !outbox.form.warnings {
            // Such a client cannot say what would be lost, so all files stay.
            put_away_only(daemon, id, &by).await?;
            removed.push(id.clone());
            continue;
        }
        let put = match put_away(daemon, id, force, Warn::Except(None), by.clone()).await {
            Ended::Away(put) => put,
            Ended::Canceled(_) => return Err(ArchiveError::Undone),
            Ended::Failed(error) => return Err(ArchiveError::Other(error)),
        };
        match put {
            Put::Blocked(warnings) => return Err(ArchiveError::Blocked(id.clone(), warnings)),
            Put::Away { cleared, .. } => {
                removed.push(id.clone());
                if let Some((path, Cleared::Left(reason))) = cleared {
                    return Err(ArchiveError::Left { path, reason });
                }
            }
        }
    }
    let removed = removed.clone();
    daemon.workspaces.remove_project(id, removed).await?;
    daemon.icons.remove(id).await;
    Ok(())
}

/// Archives a workspace and leaves its files.
async fn put_away_only(daemon: &Daemon, id: &str, by: &By) -> std::io::Result<()> {
    let at = now();
    let ids = [id.to_owned()];
    daemon.workspaces.show_archiving(&ids, Some(&at));
    let put = put_record_away(daemon, id, &at, by, &Cancel::default()).await;
    daemon.workspaces.show_archiving(&ids, None);
    put.map(drop)
}

/// The user has seen what the agents and terminals of these workspaces did. Open questions stay.
pub async fn seen(daemon: &Daemon, request: WorkspaceClearAttentionRequest) -> Answer {
    let (ids, workspace_id) = match request.workspace_id {
        Asked::Text(id) => (vec![id.clone()], Answered::Text(id)),
        Asked::List(ids) => (ids.clone(), Answered::List(ids)),
    };
    let mut results = vec![];
    for id in ids {
        let cleared = see(daemon, &id).await;
        let (cleared_agent_ids, error) = match cleared {
            Ok(agents) => (agents, None),
            Err(error) => (vec![], Some(error)),
        };
        results.push(WorkspaceClearAttentionResponsePayloadResultsItem {
            workspace_id: id,
            cleared_agent_ids,
            success: error.is_none(),
            error,
        });
    }
    let errors: Vec<_> = results.iter().filter_map(|one| one.error.clone()).collect();
    let cleared = results.iter().flat_map(|one| one.cleared_agent_ids.clone());
    let payload = WorkspaceClearAttentionResponsePayload {
        request_id: request.request_id,
        workspace_id,
        cleared_agent_ids: cleared.collect(),
        success: errors.is_empty(),
        error: (!errors.is_empty()).then(|| errors.join("; ")),
        results,
    };
    Answer::WorkspaceClearAttentionResponse(Box::new(WorkspaceClearAttentionResponse {
        r#type: Default::default(),
        payload,
    }))
}

/// Gives a workspace another title. Without one, it shows its own name again.
pub async fn rename(daemon: &Daemon, request: WorkspaceTitleSetRequest, outbox: &Outbox) -> Answer {
    let title = request.title.as_deref().map(str::trim);
    let title = title.filter(|title| !title.is_empty()).map(str::to_owned);
    let id = request.workspace_id;
    let renamed = daemon.workspaces.rename(&id, title.clone(), &now()).await;
    let error = match renamed {
        Ok(true) => None,
        Ok(false) => Some("Workspace not found".to_owned()),
        Err(error) => {
            outbox
                .log(&format!("Failed to set workspace title: {error}"))
                .await;
            Some(error.to_string())
        }
    };
    let payload = WorkspaceTitleSetResponsePayload {
        request_id: request.request_id,
        workspace_id: id,
        accepted: error.is_none(),
        title: title.filter(|_| error.is_none()),
        error,
    };
    Answer::WorkspaceTitleSetResponse(Box::new(WorkspaceTitleSetResponse {
        r#type: Default::default(),
        payload,
    }))
}

pub async fn pin(daemon: &Daemon, request: WorkspacePinSetRequest, outbox: &Outbox) -> Answer {
    let at = now();
    let pinned_at = request.pinned.then(|| at.clone());
    let id = request.workspace_id;
    let edited = daemon.workspaces.edit(&id, &at, |workspace| {
        workspace.pinned_at.clone_from(&pinned_at);
    });
    let error = match edited.await {
        Ok(Some(())) => None,
        Ok(None) => Some("Workspace not found".to_owned()),
        Err(error) => {
            tracing::error!(%error, workspace = id, "a workspace was not pinned");
            outbox
                .log(&format!("Failed to pin workspace: {error}"))
                .await;
            Some(error.to_string())
        }
    };
    let payload = WorkspacePinSetResponsePayload {
        request_id: request.request_id,
        workspace_id: id,
        accepted: error.is_none(),
        pinned_at: pinned_at.filter(|_| error.is_none()),
        error,
    };
    Answer::WorkspacePinSetResponse(Box::new(WorkspacePinSetResponse {
        r#type: Default::default(),
        payload,
    }))
}

/// Changes the notes that others keep on a workspace.
pub async fn note(daemon: &Daemon, request: WorkspaceMetadataUpdateRequest) -> Answer {
    let id = request.workspace_id;
    let at = now();
    let edited = daemon.workspaces.edit(&id, &at, |workspace| {
        patch(
            &mut workspace.metadata,
            &request.patch.into_iter().collect(),
        );
        workspace.metadata.clone()
    });
    let (metadata, error) = match edited.await {
        Ok(Some(notes)) => (Some(notes.into_iter().collect()), None),
        Ok(None) => (None, Some("Workspace not found".to_owned())),
        Err(error) => {
            tracing::error!(%error, workspace = id, "a workspace's notes were not saved");
            (None, Some(error.to_string()))
        }
    };
    let payload = WorkspaceMetadataUpdateResponsePayload {
        request_id: request.request_id,
        workspace_id: id,
        accepted: error.is_none(),
        metadata,
        error,
    };
    Answer::WorkspaceMetadataUpdateResponse(Box::new(WorkspaceMetadataUpdateResponse {
        r#type: Default::default(),
        payload,
    }))
}

/// The user wants to look at this workspace again.
pub async fn unread(daemon: &Daemon, request: WorkspaceMarkUnreadRequest) -> Answer {
    let marked = mark(daemon, &request.workspace_id).await;
    let (marked_agent_id, error) = match marked {
        Ok(agent) => (Some(agent), None),
        Err(error) => (None, Some(error)),
    };
    let payload = WorkspaceMarkUnreadResponsePayload {
        request_id: request.request_id,
        workspace_id: request.workspace_id,
        marked_agent_id,
        success: error.is_none(),
        error,
    };
    Answer::WorkspaceMarkUnreadResponse(Box::new(WorkspaceMarkUnreadResponse {
        r#type: Default::default(),
        payload,
    }))
}

/// Marks the newest agent that the user started here and has read.
async fn mark(daemon: &Daemon, workspace: &str) -> Result<String, String> {
    let entry = daemon.workspaces.find(workspace).await;
    if entry.is_none_or(|entry| entry.workspace.archived_at.is_some()) {
        return Err(ArchiveError::Unknown(workspace.into()).to_string());
    }
    let mut here = daemon.agents.all(true).await;
    here.retain(|agent| agent.workspace_id.as_deref() == Some(workspace));
    let helps = |agent: &Agent| {
        let parent = agent.parent();
        parent.is_some_and(|parent| here.iter().any(|other| other.id == parent))
    };
    let candidate = here.iter().find(|agent| {
        agent.archived_at.is_none()
            && agent.visibility == Visibility::Shown
            && !helps(agent)
            && agent.was_read().is_some()
    });
    let Some(agent) = candidate else {
        let error = format!("Workspace has no read agent to mark unread: {workspace}");
        return Err(error);
    };
    let marked = daemon.agents.unread(&agent.id).await;
    marked.map_err(|error| error.to_string())?;
    Ok(agent.id.clone())
}

async fn see(daemon: &Daemon, workspace: &str) -> Result<Vec<String>, String> {
    let entry = daemon.workspaces.find(workspace).await;
    if entry.is_none_or(|entry| entry.workspace.archived_at.is_some()) {
        return Err(ArchiveError::Unknown(workspace.into()).to_string());
    }
    let agents = daemon.agents.all(false).await.into_iter();
    let here = agents.filter(|agent| {
        agent.workspace_id.as_deref() == Some(workspace)
            && agent.archived_at.is_none()
            && agent
                .attention()
                .is_some_and(|one| one.reason != Reason::Permission)
            && agent.requests().is_empty()
    });
    let here: Vec<_> = here.map(|agent| agent.id).collect();
    let seen = daemon.agents.seen(&here).await;
    seen.map_err(|error| error.to_string())?;
    let seen = daemon.terminals.seen_in(workspace).await;
    seen.map_err(|error| error.to_string())?;
    Ok(here)
}
