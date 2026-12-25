//! Requests that throw changes away, and those that bring commits from one branch to another.

use std::sync::Arc;

use paseo_core::git::branch_name;
use paseo_protocol::{
    CheckoutDiffGetResponsePayloadError as WireError, CheckoutDiscardChangesRequest,
    CheckoutDiscardChangesResponse, CheckoutDiscardChangesResponsePayload,
    CheckoutMergeFromBaseRequest, CheckoutMergeFromBaseResponse,
    CheckoutMergeFromBaseResponsePayload, CheckoutMergeRequest, CheckoutMergeRequestStrategy,
    CheckoutMergeResponse, CheckoutMergeResponsePayload, CheckoutPullRequest, CheckoutPullResponse,
    CheckoutPullResponsePayload, CheckoutPushRequest, CheckoutPushResponse,
    CheckoutPushResponsePayload, SessionInboundMessage as Request,
    SessionOutboundMessage as Answer,
};

use super::actions::act;
use super::pull_requests::ask_again;
use super::{Reply, unknown};
use crate::adapters::git::{self, Merge, NotDone};
use crate::connections::Daemon;
use crate::workspaces::Looker;

/// Gives the request back if it is about something else.
pub async fn answer(daemon: &Arc<Daemon>, request: Request, by: Looker) -> Result<Reply, Request> {
    let answer = match request {
        Request::CheckoutDiscardChangesRequest(request) => {
            Answer::CheckoutDiscardChangesResponse(Box::new(discard(daemon, *request, by).await))
        }
        Request::CheckoutMergeRequest(request) => {
            Answer::CheckoutMergeResponse(Box::new(merge_into(daemon, *request, by).await))
        }
        Request::CheckoutMergeFromBaseRequest(request) => {
            Answer::CheckoutMergeFromBaseResponse(Box::new(merge_from(daemon, *request, by).await))
        }
        Request::CheckoutPullRequest(request) => {
            Answer::CheckoutPullResponse(Box::new(pull(daemon, *request, by).await))
        }
        Request::CheckoutPushRequest(request) => {
            Answer::CheckoutPushResponse(Box::new(send(daemon, *request, by).await))
        }
        other => return Err(other),
    };
    Ok(answer.into())
}

async fn discard(
    daemon: &Arc<Daemon>,
    request: CheckoutDiscardChangesRequest,
    by: Looker,
) -> CheckoutDiscardChangesResponse {
    let folder = request.cwd.clone();
    let paths = request.paths;
    let work = async move { git::discard(&folder, &paths).await };
    let error = act(daemon, &request.cwd, by, work).await.err();
    CheckoutDiscardChangesResponse {
        r#type: Default::default(),
        payload: CheckoutDiscardChangesResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}

async fn pull(
    daemon: &Arc<Daemon>,
    request: CheckoutPullRequest,
    by: Looker,
) -> CheckoutPullResponse {
    let folder = request.cwd.clone();
    let work = async move { git::pull(&folder).await };
    let error = act(daemon, &request.cwd, by, work).await.err();
    if error.is_none() {
        ask_again(daemon, &request.cwd).await;
    }
    CheckoutPullResponse {
        r#type: Default::default(),
        payload: CheckoutPullResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}

async fn send(
    daemon: &Arc<Daemon>,
    request: CheckoutPushRequest,
    by: Looker,
) -> CheckoutPushResponse {
    let folder = request.cwd.clone();
    let all = daemon.workspaces.all_worktrees().to_owned();
    let work = async move { git::send(&folder, &all).await };
    let error = act(daemon, &request.cwd, by, work).await.err();
    if error.is_none() {
        ask_again(daemon, &request.cwd).await;
    }
    CheckoutPushResponse {
        r#type: Default::default(),
        payload: CheckoutPushResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}

async fn merge_from(
    daemon: &Arc<Daemon>,
    request: CheckoutMergeFromBaseRequest,
    by: Looker,
) -> CheckoutMergeFromBaseResponse {
    let folder = request.cwd.clone();
    let base = request.base_ref;
    let only_clean = request.require_clean_target != Some(false);
    let all = daemon.workspaces.all_worktrees().to_owned();
    let work = async move { git::merge_from(&folder, base.as_deref(), only_clean, &all).await };
    let error = act(daemon, &request.cwd, by, work).await.err();
    if error.is_none() {
        ask_again(daemon, &request.cwd).await;
    }
    CheckoutMergeFromBaseResponse {
        r#type: Default::default(),
        payload: CheckoutMergeFromBaseResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}

async fn merge_into(
    daemon: &Arc<Daemon>,
    request: CheckoutMergeRequest,
    by: Looker,
) -> CheckoutMergeResponse {
    let error = try_merge_into(daemon, &request, by).await.err();
    CheckoutMergeResponse {
        r#type: Default::default(),
        payload: CheckoutMergeResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}

async fn try_merge_into(
    daemon: &Arc<Daemon>,
    request: &CheckoutMergeRequest,
    by: Looker,
) -> Result<(), WireError> {
    let folder = request.cwd.clone();
    let state = daemon.workspaces.repository(&folder).await;
    let state = state.map_err(|error| unknown(&error))?;
    let state = state.ok_or_else(|| unknown(&NotDone::NoRepository(folder.clone())))?;
    if request.require_clean_target == Some(true) && state.dirty {
        return Err(unknown(&NotDone::Dirty));
    }
    let base = state.base.map(|base| branch_name(&base.name).to_owned());
    let base = request.base_ref.clone().or(base);
    let base = base.filter(|base| !base.is_empty());
    let base = base.ok_or_else(|| unknown(&"Base branch is required for merge"))?;
    let base = base.strip_prefix("origin/").unwrap_or(&base).to_owned();
    let how = match request.strategy {
        Some(CheckoutMergeRequestStrategy::Squash) => Merge::Squashed,
        _ => Merge::Whole,
    };
    let all = daemon.workspaces.all_worktrees().to_owned();
    let work = async move { git::merge_into(&folder, &base, how, &all).await };
    let place = act(daemon, &request.cwd, by, work).await?;
    if place != request.cwd {
        daemon.workspaces.look(&place, by);
        daemon.workspaces.read_again(&place).await;
    }
    ask_again(daemon, &place).await;
    Ok(())
}
