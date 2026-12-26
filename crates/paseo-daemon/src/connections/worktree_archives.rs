//! Archives by the path of a worktree, as `paseo worktree archive` does: everything that works in the worktree, and
//! then the worktree itself.

use std::sync::Arc;

use futures_util::future::join_all;
use paseo_protocol::{
    CheckoutDiffGetResponsePayloadError as CheckoutError,
    CheckoutDiffGetResponsePayloadErrorCode as ErrorCode, PaseoWorktreeArchiveRequest,
    PaseoWorktreeArchiveRequestScope as Scope, PaseoWorktreeArchiveResponse,
    PaseoWorktreeArchiveResponsePayload,
    PaseoWorktreeArchiveResponsePayloadDirectoryLeftBehind as LeftBehind, WorkspaceArchiveWarning,
};

use super::Daemon;
use super::clearing::{self, Stopped};
use super::lanes::{Cancel, Ended};
use super::outbox::Outbox;
use super::workspace_requests::{
    By, Put, Warn, put_away, put_record_away, summary, warnings_about,
};
use crate::agents::now;
use crate::workspaces::Cleared;

/// Why nothing was archived.
#[derive(Debug, thiserror::Error)]
enum NotAway {
    #[error("Worktree is not a Paseo-owned worktree")]
    NotOurs,
    #[error("{}", summary(.0).unwrap_or_default())]
    Blocked(Vec<WorkspaceArchiveWarning>),
    #[error("{0}")]
    Failed(String),
}

#[derive(Default)]
struct Archived {
    agents: Vec<String>,
    cleared: Option<(String, Cleared)>,
}

pub async fn archive(
    daemon: &Arc<Daemon>,
    request: PaseoWorktreeArchiveRequest,
    outbox: &Outbox,
) -> PaseoWorktreeArchiveResponse {
    let mut payload = PaseoWorktreeArchiveResponsePayload {
        success: false,
        removed_agents: Some(vec![]),
        removed_directory: None,
        directory_left_behind: None,
        warnings: None,
        error: None,
        request_id: request.request_id.clone(),
    };
    match put(daemon, request, outbox).await {
        Ok(archived) => {
            payload.success = true;
            payload.removed_agents = Some(archived.agents);
            payload.removed_directory = Some(matches!(archived.cleared, Some((_, Cleared::Gone))));
            if let Some((path, Cleared::Left(reason))) = archived.cleared {
                payload.directory_left_behind = Some(LeftBehind { path, reason });
            }
        }
        Err(error) => {
            payload.error = Some(CheckoutError {
                code: match error {
                    NotAway::Failed(_) => ErrorCode::UNKNOWN,
                    _ => ErrorCode::NOTALLOWED,
                },
                message: error.to_string(),
            });
            if let NotAway::Blocked(warnings) = error {
                payload.warnings = Some(warnings);
            }
        }
    }
    PaseoWorktreeArchiveResponse {
        r#type: Default::default(),
        payload,
    }
}

async fn put(
    daemon: &Arc<Daemon>,
    request: PaseoWorktreeArchiveRequest,
    outbox: &Outbox,
) -> Result<Archived, NotAway> {
    let force = request.force == Some(true);
    let path = target(daemon, &request).await?;
    if request.scope == Some(Scope::Worktree) {
        return all_there(daemon, &path, force, outbox).await;
    }
    let id = match request.workspace_id.filter(|id| !id.is_empty()) {
        Some(id) => Some(id),
        None => daemon.workspaces.at_path(&path).await,
    };
    let Some(id) = id else {
        tracing::warn!(path, "no workspace is there to archive");
        return Ok(Archived::default());
    };
    if daemon.workspaces.find(&id).await.is_none() {
        tracing::warn!(id, "there is no such workspace to archive");
        return Ok(Archived::default());
    }
    match put_away(daemon, &id, force, Warn::of(outbox), By::client(outbox)).await {
        Ended::Away(Put::Away {
            agents, cleared, ..
        }) => Ok(Archived { agents, cleared }),
        Ended::Away(Put::Blocked(warnings)) => Err(NotAway::Blocked(warnings)),
        Ended::Canceled(_) => Err(NotAway::Failed("Workspace archive was undone".into())),
        Ended::Failed(error) => Err(NotAway::Failed(error)),
    }
}

/// The folder that a client means.
async fn target(daemon: &Daemon, request: &PaseoWorktreeArchiveRequest) -> Result<String, NotAway> {
    let given = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    if let Some(path) = given(&request.worktree_path) {
        return Ok(path);
    }
    let (Some(repository), Some(branch)) = (given(&request.repo_root), given(&request.branch_name))
    else {
        return Err(NotAway::Failed(
            "worktreePath, worktreeSlug, or repoRoot+branchName is required".into(),
        ));
    };
    let made = daemon.workspaces.made_worktrees(&repository).await;
    let made = made.map_err(|error| NotAway::Failed(error.to_string()))?;
    let mut made = made.into_iter().map(|place| place.worktree);
    let found = made.find(|worktree| worktree.branch.as_ref() == Some(&branch));
    found
        .map(|worktree| worktree.path)
        .ok_or_else(|| NotAway::Failed(format!("Paseo worktree not found for branch {branch}")))
}

/// Archives every workspace in the worktree at `path`, and deletes it.
async fn all_there(
    daemon: &Daemon,
    path: &str,
    force: bool,
    outbox: &Outbox,
) -> Result<Archived, NotAway> {
    let workspaces = &daemon.workspaces;
    let own = workspaces.own_at(path).await.ok_or(NotAway::NotOurs)?;
    let _turn = workspaces.turn_at(&own.root).await;
    let leaving = workspaces.in_worktree(&own).await;
    let ids: Vec<_> = leaving.iter().map(|one| one.workspace_id.clone()).collect();
    if outbox.form.warnings && !force {
        let lost = clearing::loss_of_worktree(daemon, &own, &ids).await;
        let warnings = warnings_about(daemon, &ids, lost, None).await;
        if !warnings.is_empty() {
            return Err(NotAway::Blocked(warnings));
        }
    }
    // Their commands must not write to a folder that is being deleted.
    join_all(ids.iter().map(|id| workspaces.setups.stop(id))).await;
    let at = now();
    workspaces.show_archiving(&ids, Some(&at));
    let archived = async {
        let mut agents = vec![];
        let mut away = vec![];
        // Nobody can undo this, because it is not about one workspace.
        let cancel = Cancel::default();
        let by = By::client(outbox);
        for workspace in &leaving {
            let id = &workspace.workspace_id;
            match put_record_away(daemon, id, &at, &by, &cancel).await {
                Ok(archived) => {
                    agents.extend(archived.into_iter().flatten());
                    away.push(workspace);
                }
                Err(error) => {
                    tracing::warn!(%error, workspace = id, "a workspace was not archived");
                }
            }
        }
        match clearing::clear_worktree(daemon, &own, &away, force, &cancel).await {
            Ok(cleared) => Ok(Archived { agents, cleared }),
            Err(Stopped::Canceled) => Ok(Archived {
                agents,
                cleared: None,
            }),
            Err(Stopped::Failed(why)) => Err(NotAway::Failed(why)),
        }
    };
    let archived = archived.await;
    workspaces.show_archiving(&ids, None);
    archived
}
