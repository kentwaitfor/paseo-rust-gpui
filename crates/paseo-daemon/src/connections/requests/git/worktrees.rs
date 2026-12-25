//! Worktrees that Paseo makes for workspaces.

use std::sync::Arc;

use paseo_core::agents::title_from;
use paseo_core::git::Wanted;
use paseo_core::workspaces::Wishes;
use paseo_protocol::{
    CheckoutDiffGetResponsePayloadError as CheckoutError,
    CheckoutDiffGetResponsePayloadErrorCode as ErrorCode, CreatePaseoWorktreeRequest,
    CreatePaseoWorktreeRequestAction as OldAction, CreatePaseoWorktreeResponse,
    CreatePaseoWorktreeResponsePayload, PaseoWorktreeListRequest, PaseoWorktreeListResponse,
    PaseoWorktreeListResponsePayload,
    PaseoWorktreeListResponsePayloadWorktreesItem as ListedWorktree, WorkspaceBaseBranchSetRequest,
    WorkspaceBaseBranchSetResponse, WorkspaceBaseBranchSetResponsePayload,
    WorkspaceCreateRequestSourceWorktree, WorkspaceCreateRequestSourceWorktreeAction as Action,
};

use super::unknown;
use crate::agents::now;
use crate::connections::{Daemon, describe, setup_requests};
use crate::workspaces::Source;

/// What the daemon cannot do yet.
const OF_PULL_REQUEST: &str = "make a worktree for a pull request";

/// What a client wants in the worktree of a new workspace.
pub fn source(asked: WorkspaceCreateRequestSourceWorktree) -> Result<Source, &'static str> {
    if asked.checkout_source.is_some() || asked.github_pr_number.is_some() {
        return Err(OF_PULL_REQUEST);
    }
    let is_known = asked.action == Some(Action::Checkout);
    Ok(Source {
        folder: asked.cwd,
        name: asked.worktree_slug,
        wanted: match is_known {
            true => known(asked.ref_name),
            false => Wanted::New {
                name: asked.branch_name.map(|name| name.trim().to_owned()),
                base: asked.ref_name.or(asked.base_branch),
            },
        },
    })
}

fn known(branch: Option<String>) -> Wanted {
    Wanted::Known(branch.unwrap_or_default().trim().to_owned())
}

pub async fn create(
    daemon: &Arc<Daemon>,
    request: CreatePaseoWorktreeRequest,
) -> Result<CreatePaseoWorktreeResponse, &'static str> {
    if request.checkout_source.is_some() || request.github_pr_number.is_some() {
        return Err(OF_PULL_REQUEST);
    }
    let source = Source {
        folder: Some(request.cwd),
        name: request.worktree_slug,
        wanted: match request.action {
            Some(OldAction::Checkout) => known(request.ref_name),
            _ => Wanted::New {
                name: None,
                base: request.ref_name,
            },
        },
    };
    let prompt = match request.first_agent_context {
        Some(first) => first.prompt,
        None => request.name_context,
    };
    let wishes = Wishes {
        title: prompt.as_deref().and_then(title_from),
        project: request.project_id,
        ..Wishes::default()
    };
    let created = daemon.workspaces.create_in_worktree(source, wishes).await;
    let (workspace, error, error_code) = match created {
        Ok(entry) => {
            setup_requests::begin(daemon, &entry.workspace);
            (Some(describe::new_worktree(entry)), None, None)
        }
        Err(error) => {
            tracing::warn!(%error, "a worktree was not made");
            let code = error.code().to_owned();
            (None, Some(error.to_string()), Some(code))
        }
    };
    Ok(CreatePaseoWorktreeResponse {
        r#type: Default::default(),
        payload: CreatePaseoWorktreeResponsePayload {
            workspace,
            error,
            error_code,
            setup_terminal_id: None,
            setup_skipped_reason: None,
            request_id: request.request_id,
        },
    })
}

pub async fn set_base(
    daemon: &Daemon,
    request: WorkspaceBaseBranchSetRequest,
) -> WorkspaceBaseBranchSetResponse {
    let id = request.workspace_id;
    let at = now();
    let set = daemon.workspaces.set_base(&id, &request.base_ref, &at);
    let (base_ref, error) = match set.await {
        Ok(base) => (Some(base), None),
        Err(error) => (None, Some(error.to_string())),
    };
    WorkspaceBaseBranchSetResponse {
        r#type: Default::default(),
        payload: WorkspaceBaseBranchSetResponsePayload {
            request_id: request.request_id,
            workspace_id: id,
            accepted: base_ref.is_some(),
            base_ref,
            error,
        },
    }
}

pub async fn list(daemon: &Daemon, request: PaseoWorktreeListRequest) -> PaseoWorktreeListResponse {
    let folder = request.repo_root.or(request.cwd);
    let found = match folder.filter(|folder| !folder.is_empty()) {
        Some(folder) => daemon.workspaces.made_worktrees(&folder).await,
        None => {
            let error = CheckoutError {
                code: ErrorCode::UNKNOWN,
                message: "cwd or repoRoot is required".into(),
            };
            return listed(vec![], Some(error), request.request_id);
        }
    };
    let error = found.as_ref().err().map(unknown);
    let found = found.unwrap_or_default().into_iter();
    let found = found.map(|place| ListedWorktree {
        worktree_path: place.worktree.path,
        created_at: place.created_at,
        branch_name: Some(place.worktree.branch),
        head: Some(place.worktree.head),
    });
    listed(found.collect(), error, request.request_id)
}

fn listed(
    worktrees: Vec<ListedWorktree>,
    error: Option<CheckoutError>,
    request_id: String,
) -> PaseoWorktreeListResponse {
    PaseoWorktreeListResponse {
        r#type: Default::default(),
        payload: PaseoWorktreeListResponsePayload {
            worktrees,
            error,
            request_id,
        },
    }
}
