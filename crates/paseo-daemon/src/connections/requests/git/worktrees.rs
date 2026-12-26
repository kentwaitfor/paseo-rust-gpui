//! Worktrees that Paseo makes for workspaces.

use std::sync::Arc;

use paseo_core::agents::title_from;
use paseo_core::git::Wanted;
use paseo_core::workspaces::Wishes;
use paseo_protocol::{
    ChangeRequestCheckoutSource, CheckoutDiffGetResponsePayloadError as CheckoutError,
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
use crate::connections::new_worktrees::{self, Goal, Place, Wish};
use crate::connections::{Daemon, agent_requests, describe, naming, setup_requests};

/// What a client wants in the worktree of a new workspace.
pub fn source(asked: WorkspaceCreateRequestSourceWorktree) -> Result<Wish, &'static str> {
    let offer = offer(asked.checkout_source, asked.github_pr_number)?;
    let branch = asked.branch_name.map(|name| name.trim().to_owned());
    let goal = match (offer, asked.action) {
        (Some((number, host)), action) => Goal::PullRequest {
            number,
            host,
            head: asked.ref_name,
            place: match action {
                Some(Action::BranchOff) => Place::NewBranch(branch),
                _ => Place::Itself,
            },
        },
        (None, Some(Action::Checkout)) => Goal::Branch(known(asked.ref_name)),
        (None, _) => Goal::Branch(Wanted::New {
            name: branch,
            base: asked.ref_name.or(asked.base_branch),
        }),
    };
    Ok(Wish {
        folder: asked.cwd,
        name: asked.worktree_slug,
        goal,
    })
}

/// The number of the pull request that is meant, and the kind of its host.
fn offer(
    named: Option<ChangeRequestCheckoutSource>,
    older: Option<i64>,
) -> Result<Option<(u64, Option<String>)>, &'static str> {
    let (number, host) = match (named, older) {
        (Some(named), _) => (named.number, named.forge),
        (None, Some(number)) => (number, None),
        (None, None) => return Ok(None),
    };
    let number = u64::try_from(number).ok().filter(|number| *number > 0);
    let number = number.ok_or("find a pull request without a number")?;
    Ok(Some((number, host.filter(|host| !host.is_empty()))))
}

fn known(branch: Option<String>) -> Wanted {
    Wanted::Known(branch.unwrap_or_default().trim().to_owned())
}

pub async fn create(
    daemon: &Arc<Daemon>,
    request: CreatePaseoWorktreeRequest,
    looks_at: Option<String>,
) -> Result<CreatePaseoWorktreeResponse, &'static str> {
    let wish = source(WorkspaceCreateRequestSourceWorktree {
        kind: Default::default(),
        cwd: Some(request.cwd),
        project_id: None,
        action: request.action.map(|action| match action {
            OldAction::BranchOff => Action::BranchOff,
            OldAction::Checkout => Action::Checkout,
        }),
        ref_name: request.ref_name,
        base_branch: None,
        branch_name: None,
        checkout_source: request.checkout_source,
        github_pr_number: request.github_pr_number,
        worktree_slug: request.worktree_slug,
    })?;
    let has_words = request.name_context.as_ref();
    let expects_agent = request.first_agent_context.is_some()
        || request.attachments.is_some()
        || has_words.is_some_and(|words| !words.is_empty());
    let (prompt, attached) = match request.first_agent_context {
        Some(first) => (first.prompt, first.attachments),
        None => (request.name_context, request.attachments),
    };
    let wishes = Wishes {
        title: prompt.as_deref().and_then(title_from),
        project: request.project_id,
        expects_agent,
        ..Wishes::default()
    };
    let first = agent_requests::first_words(prompt, attached);
    let created = new_worktrees::make(&daemon.workspaces, &daemon.code_hosts, wish, wishes).await;
    let mut setup_skipped_reason = None;
    let (workspace, error, error_code) = match created {
        Ok(entry) => {
            let source = entry.workspace.untrusted_source();
            setup_skipped_reason = source.map(|source| source.warning());
            naming::after(daemon, looks_at, &first, None).name_with_branch(&entry.workspace);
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
            setup_skipped_reason,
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
