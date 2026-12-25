//! What Git says about the folder of a workspace.

use std::sync::Arc;

use paseo_core::git::{Distance, PUBLISH_REMOTE, Upstream};
use paseo_protocol::{
    CheckoutDiffGetResponsePayloadError, CheckoutDiffGetResponsePayloadErrorCode,
    CheckoutStatusRequest, CheckoutStatusResponse, CheckoutStatusResponsePayload,
    CheckoutStatusResponsePayloadOption, CheckoutStatusResponsePayloadOption2,
    CheckoutStatusResponsePayloadOption2AheadBehind,
    CheckoutStatusResponsePayloadOptionBaseRefBranch,
    CheckoutStatusResponsePayloadOptionUpstreamState as UpstreamState,
    SessionInboundMessage as Request, SessionOutboundMessage,
};

use super::Reply;
use crate::adapters::git::Report;
use crate::connections::Daemon;
use crate::connections::outbox::Outbox;

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    _text: &str,
    _outbox: &Outbox,
) -> Result<Reply, Request> {
    let answer = match request {
        Request::CheckoutStatusRequest(request) => {
            SessionOutboundMessage::CheckoutStatusResponse(Box::new(status(daemon, *request).await))
        }
        other => return Err(other),
    };
    Ok(answer.into())
}

async fn status(daemon: &Daemon, request: CheckoutStatusRequest) -> CheckoutStatusResponse {
    let folder = daemon.workspaces.absolute(&request.cwd);
    let payload = match daemon.workspaces.repository(&folder).await {
        Ok(Some(report)) => {
            CheckoutStatusResponsePayload::Option_(Box::new(describe(report, request)))
        }
        Ok(None) => {
            let mut none = no_repository(request);
            none.upstream_ref = Some(None);
            none.worktree_relative_cwd = Some(None);
            CheckoutStatusResponsePayload::Option(Box::new(none))
        }
        Err(error) => {
            let mut none = no_repository(request);
            none.error = Some(CheckoutDiffGetResponsePayloadError {
                code: CheckoutDiffGetResponsePayloadErrorCode::UNKNOWN,
                message: error.to_string(),
            });
            CheckoutStatusResponsePayload::Option(Box::new(none))
        }
    };
    CheckoutStatusResponse {
        r#type: Default::default(),
        payload,
    }
}

fn describe(
    report: Report,
    request: CheckoutStatusRequest,
) -> CheckoutStatusResponsePayloadOption2 {
    let count = |count: u32| f64::from(count).into();
    let base = report.base;
    let on = base
        .as_ref()
        .map(|base| base.branch(report.branch.as_deref()));
    let name = base.as_ref().map(|base| base.branch.clone());
    let reference = base.map(|base| base.reference);
    let (state, followed) = match report.upstream {
        Upstream::Tracked {
            reference,
            distance,
        } => (UpstreamState::Tracked, Some((reference, distance))),
        Upstream::Gone => (UpstreamState::Gone, None),
        Upstream::None => (UpstreamState::None, None),
        Upstream::Unknown => (UpstreamState::Unknown, None),
    };
    let (upstream, distance): (_, Option<Distance>) = followed.unzip();
    CheckoutStatusResponsePayloadOption2 {
        cwd: request.cwd,
        request_id: request.request_id,
        error: None,
        base_ref: name
            .as_deref()
            .map(|name| paseo_core::git::branch_name(name).to_owned()),
        base_ref_exact: Some(name),
        comparison_base_ref: Some(reference.clone()),
        default_base_ref: Some(reference),
        base_ref_branch: Some(
            on.map(|on| CheckoutStatusResponsePayloadOptionBaseRefBranch {
                branch: on.branch,
                remote: on.remote,
                is_current: on.is_current,
            }),
        ),
        upstream_ref: Some(upstream),
        upstream_state: Some(state),
        ahead_of_origin: distance.map(|distance| count(distance.ahead)),
        behind_of_origin: distance.map(|distance| count(distance.behind)),
        ahead_behind: report
            .apart
            .map(|apart| CheckoutStatusResponsePayloadOption2AheadBehind {
                ahead: count(apart.ahead),
                behind: count(apart.behind),
            }),
        pull_remote: Some(report.pull_remote),
        // Older apps only offer the first push if it goes to `origin`.
        first_push_remote: Some(
            report
                .push_remote
                .clone()
                .filter(|remote| remote == PUBLISH_REMOTE),
        ),
        push_remote: Some(report.push_remote),
        worktree_relative_cwd: Some(report.below_root),
        forge_web: None,
        is_git: Default::default(),
        is_paseo_owned_worktree: Default::default(),
        repo_root: report.root,
        main_repo_root: Some(report.main_root),
        current_branch: report.branch,
        is_dirty: report.dirty,
        has_remote: report.remote.is_some(),
        remote_url: report.remote,
    }
}

fn no_repository(request: CheckoutStatusRequest) -> CheckoutStatusResponsePayloadOption {
    CheckoutStatusResponsePayloadOption {
        cwd: request.cwd,
        request_id: request.request_id,
        error: None,
        base_ref_exact: None,
        comparison_base_ref: None,
        default_base_ref: None,
        base_ref_branch: None,
        upstream_ref: None,
        upstream_state: None,
        pull_remote: None,
        push_remote: None,
        first_push_remote: None,
        worktree_relative_cwd: None,
        forge_web: None,
        is_git: Default::default(),
        is_paseo_owned_worktree: Default::default(),
        repo_root: (),
        current_branch: (),
        is_dirty: (),
        base_ref: (),
        ahead_behind: (),
        ahead_of_origin: (),
        behind_of_origin: (),
        has_remote: false,
        remote_url: (),
    }
}
