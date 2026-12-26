//! Brings workspaces back that were put away.

use std::path::Path;
use std::sync::Arc;

use paseo_core::workspaces::{Workspace, WorkspaceKind};
use paseo_protocol::{
    SessionOutboundMessage as Answer, WorkspaceArchiveUndoRequest, WorkspaceArchiveUndoResponse,
    WorkspaceArchiveUndoResponsePayload, WorkspaceRecoveryInspectRequest,
    WorkspaceRecoveryInspectResponse, WorkspaceRecoveryInspectResponsePayload,
    WorkspaceRecoveryRestoreRequest, WorkspaceRecoveryRestoreResponse,
    WorkspaceRecoveryRestoreResponsePayload, WorkspaceRecoveryState,
    WorkspaceRecoveryStateRecoverable, WorkspaceRecoveryStateUnavailable,
};

use super::{Daemon, merge_archives};
use crate::workspaces::Entry;

/// What it takes to bring a workspace back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Way {
    /// Its folder is still there.
    Unarchive,
    /// Its folder was made by the daemon, and is made again without the files.
    NewFolder,
    /// Its worktree is gone, and Git can make it again from this repository.
    Worktree(String),
}

/// Why a workspace cannot come back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Lost {
    #[error("This workspace is no longer known to the host.")]
    Workspace,
    #[error("This workspace is not archived, but it is unavailable from the host.")]
    NotAway,
    #[error("The project for this archived workspace no longer exists.")]
    Project,
    #[error("The archived workspace directory no longer exists and cannot be recreated.")]
    Folder,
    #[error("The source repository needed to unarchive this workspace no longer exists.")]
    Repository,
}

impl Lost {
    fn code(self) -> &'static str {
        match self {
            Self::Workspace => "workspace_not_found",
            Self::NotAway => "workspace_not_archived",
            Self::Project => "project_not_found",
            Self::Folder => "workspace_directory_missing",
            Self::Repository => "project_directory_missing",
        }
    }
}

/// How a workspace can come back.
pub async fn way(daemon: &Daemon, id: &str) -> Result<(Way, Workspace), Lost> {
    let entry = daemon.workspaces.find(id).await.ok_or(Lost::Workspace)?;
    let workspace = entry.workspace;
    if workspace.archived_at.is_none() {
        return Err(Lost::NotAway);
    }
    if workspace.project_id.is_some() && entry.project.is_none() {
        return Err(Lost::Project);
    }
    let way = if Path::new(&workspace.cwd).is_dir() {
        Way::Unarchive
    } else if daemon.workspaces.made_for(&workspace).is_some() {
        Way::NewFolder
    } else if workspace.kind != WorkspaceKind::Worktree {
        return Err(Lost::Folder);
    } else {
        // Older versions did not save where the repository is.
        let project = entry.project.map(|project| project.root_path);
        let source = workspace.main_repo_root.clone().or(project);
        match source.filter(|source| Path::new(source).is_dir()) {
            Some(source) => Way::Worktree(source),
            None => return Err(Lost::Repository),
        }
    };
    Ok((way, workspace))
}

/// The branch that a workspace was on. `None` if it was on none.
fn branch(workspace: &Workspace) -> Option<String> {
    match workspace.head() {
        Some(head) => head.strip_prefix("refs/heads/").map(str::to_owned),
        None => workspace.branch.clone().filter(|name| !name.is_empty()),
    }
}

pub async fn inspect(daemon: &Daemon, request: WorkspaceRecoveryInspectRequest) -> Answer {
    let workspace_id = request.workspace_id;
    let state = match way(daemon, &workspace_id).await {
        Ok((way, workspace)) => {
            WorkspaceRecoveryState::Recoverable(Box::new(WorkspaceRecoveryStateRecoverable {
                kind: Default::default(),
                workspace_id,
                workspace_name: workspace.name().into(),
                action: match way {
                    Way::Unarchive => "unarchive",
                    Way::NewFolder => "recreate_directory",
                    Way::Worktree(_) => "restore",
                }
                .into(),
                // A new folder is empty, so no branch comes back.
                branch: branch(&workspace).filter(|_| way != Way::NewFolder),
            }))
        }
        Err(lost) => {
            WorkspaceRecoveryState::Unavailable(Box::new(WorkspaceRecoveryStateUnavailable {
                kind: Default::default(),
                workspace_id,
                reason: lost.code().into(),
                message: lost.to_string(),
            }))
        }
    };
    Answer::WorkspaceRecoveryInspectResponse(Box::new(WorkspaceRecoveryInspectResponse {
        r#type: Default::default(),
        payload: WorkspaceRecoveryInspectResponsePayload {
            request_id: request.request_id,
            state,
        },
    }))
}

/// Brings a workspace back with its agents, when its turn comes.
pub async fn bring_back(daemon: &Arc<Daemon>, id: &str) -> Result<(), String> {
    let (this, name) = (Arc::clone(daemon), id.to_owned());
    let back = daemon.lanes.come_back(id, false, move |_| async move {
        bring_back_now(&this, &name).await
    });
    back.await
}

/// Opening a folder brings its archived workspace back. The agents come with it.
pub async fn with_agents(daemon: &Daemon, opened: Entry) -> Entry {
    if let Some(since) = &opened.back_since {
        let id = &opened.workspace.workspace_id;
        merge_archives::note_again(daemon, &opened.workspace).await;
        daemon.agents.unarchive_all(id, since, true).await;
        daemon.workspaces.is_back(id);
    }
    opened
}

async fn bring_back_now(daemon: &Daemon, id: &str) -> Result<(), String> {
    let found = daemon.workspaces.find(id).await;
    let found = found.ok_or_else(|| Lost::Workspace.to_string())?;
    // Somebody may still delete the worktree.
    let _turn = daemon.workspaces.turn(&found.workspace).await;
    let (way, workspace) = way(daemon, id).await.map_err(|lost| lost.to_string())?;
    match way {
        Way::Unarchive => {}
        Way::NewFolder => {
            let made = tokio::fs::create_dir_all(&workspace.cwd).await;
            made.map_err(|error| error.to_string())?;
        }
        Way::Worktree(source) => {
            let made = daemon.workspaces.make_again(&workspace, &source).await;
            made.map_err(|error| error.to_string())?;
        }
    }
    merge_archives::note_again(daemon, &workspace).await;
    let back = daemon.workspaces.bring_back(id).await;
    if let Some(since) = back.map_err(|error| error.to_string())? {
        daemon.agents.unarchive_all(id, &since, true).await;
        daemon.workspaces.is_back(id);
    }
    Ok(())
}

pub async fn restore(daemon: &Arc<Daemon>, request: WorkspaceRecoveryRestoreRequest) -> Answer {
    let back = bring_back(daemon, &request.workspace_id).await;
    if let Err(error) = &back {
        tracing::warn!(%error, workspace = request.workspace_id, "it did not come back");
    }
    Answer::WorkspaceRecoveryRestoreResponse(Box::new(WorkspaceRecoveryRestoreResponse {
        r#type: Default::default(),
        payload: WorkspaceRecoveryRestoreResponsePayload {
            request_id: request.request_id,
            workspace_id: request.workspace_id,
            accepted: back.is_ok(),
            error: back.err(),
        },
    }))
}

/// Takes back that a workspace was archived, also while that still goes on.
pub async fn undo(daemon: &Arc<Daemon>, request: WorkspaceArchiveUndoRequest) -> Answer {
    let (this, id) = (Arc::clone(daemon), request.workspace_id.clone());
    let back = daemon
        .lanes
        .come_back(&request.workspace_id, true, move |since| async move {
            let entry = this.workspaces.find(&id).await;
            let entry = entry.ok_or_else(|| format!("Workspace not found: {id}"))?;
            if entry.workspace.archived_at.is_some() {
                return bring_back_now(&this, &id).await;
            }
            // It stopped before the workspace was away, but its agents may be.
            if let Some(since) = since {
                this.workspaces.returns(&id);
                this.agents.unarchive_all(&id, &since, false).await;
                this.workspaces.is_back(&id);
            }
            Ok(())
        });
    let back = back.await;
    if let Err(error) = &back {
        tracing::warn!(%error, workspace = request.workspace_id, "it was not undone");
    }
    Answer::WorkspaceArchiveUndoResponse(Box::new(WorkspaceArchiveUndoResponse {
        r#type: Default::default(),
        payload: WorkspaceArchiveUndoResponsePayload {
            request_id: request.request_id,
            workspace_id: request.workspace_id,
            accepted: back.is_ok(),
            error: back.err(),
        },
    }))
}
