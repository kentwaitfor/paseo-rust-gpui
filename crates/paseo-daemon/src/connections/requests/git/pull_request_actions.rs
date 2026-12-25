//! Requests that open a pull request, merge it, or let its host merge it later.

use std::sync::Arc;

use paseo_core::pull_requests::{Action, Current, Method, NewRequest, NotAllowed};
use paseo_protocol::{
    CheckoutDiffGetResponsePayloadError as WireError, CheckoutForgeSetAutoMergeRequest,
    CheckoutForgeSetAutoMergeRequestMergeMethod as ForgeMethod, CheckoutForgeSetAutoMergeResponse,
    CheckoutForgeSetAutoMergeResponsePayload, CheckoutGithubSetAutoMergeRequest,
    CheckoutGithubSetAutoMergeRequestMergeMethod as GithubMethod,
    CheckoutGithubSetAutoMergeResponse, CheckoutGithubSetAutoMergeResponsePayload,
    CheckoutPrCreateRequest, CheckoutPrCreateResponse, CheckoutPrCreateResponsePayload,
    CheckoutPrMergeRequest, CheckoutPrMergeRequestMergeMethod as MergeMethod,
    CheckoutPrMergeResponse, CheckoutPrMergeResponsePayload, SessionInboundMessage as Request,
    SessionOutboundMessage as Answer,
};

use super::actions::{act, finish};
use super::pull_requests::ask_again;
use super::{Reply, unknown};
use crate::adapters::git;
use crate::code_hosts::Opened;
use crate::connections::agent_requests::on_screen;
use crate::connections::describe::number;
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, wording};
use crate::workspaces::Looker;

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    let by = outbox.looker();
    let answer = match request {
        Request::CheckoutPrCreateRequest(request) => {
            Answer::CheckoutPrCreateResponse(Box::new(create(daemon, *request, outbox).await))
        }
        Request::CheckoutPrMergeRequest(request) => {
            Answer::CheckoutPrMergeResponse(Box::new(merge(daemon, *request, by).await))
        }
        Request::CheckoutForgeSetAutoMergeRequest(request) => {
            Answer::CheckoutForgeSetAutoMergeResponse(Box::new(
                merge_later(daemon, *request, by).await,
            ))
        }
        // What older apps say.
        Request::CheckoutGithubSetAutoMergeRequest(request) => {
            let answer = merge_later(daemon, renamed(*request), by).await.payload;
            Answer::CheckoutGithubSetAutoMergeResponse(Box::new(
                CheckoutGithubSetAutoMergeResponse {
                    r#type: Default::default(),
                    payload: CheckoutGithubSetAutoMergeResponsePayload {
                        cwd: answer.cwd,
                        enabled: answer.enabled,
                        success: answer.success,
                        error: answer.error,
                        request_id: answer.request_id,
                    },
                },
            ))
        }
        other => return Err(other),
    };
    Ok(answer.into())
}

async fn create(
    daemon: &Arc<Daemon>,
    request: CheckoutPrCreateRequest,
    outbox: &Outbox,
) -> CheckoutPrCreateResponse {
    let trimmed = |text: Option<String>| text.unwrap_or_default().trim().to_owned();
    let text = (trimmed(request.title), trimmed(request.body));
    let work = open(
        Arc::clone(daemon),
        request.cwd.clone(),
        text,
        request.base_ref,
        on_screen(outbox),
    );
    let done = act(daemon, &request.cwd, outbox.looker(), work).await;
    if done.is_ok() {
        ask_again(daemon, &request.cwd).await;
    }
    let (opened, error) = match done {
        Ok(opened) => (Some(opened), None),
        Err(error) => (None, Some(error)),
    };
    CheckoutPrCreateResponse {
        r#type: Default::default(),
        payload: CheckoutPrCreateResponsePayload {
            cwd: request.cwd,
            number: opened.as_ref().map(|opened| number(opened.number)),
            url: opened.map(|opened| opened.url),
            error,
            request_id: request.request_id,
        },
    }
}

/// A small model writes what is empty in the text.
async fn open(
    daemon: Arc<Daemon>,
    cwd: String,
    (mut title, mut body): (String, String),
    base: Option<String>,
    looks_at: Option<String>,
) -> Result<Opened, WireError> {
    let folder = daemon.workspaces.absolute(&cwd);
    let base = base.as_deref();
    if title.is_empty() || body.is_empty() {
        git::need_repository(&cwd).await?;
        let written = wording::pull_request(&daemon, &cwd, looks_at.as_deref(), base).await;
        let written = written.map_err(|error| unknown(&error))?;
        if title.is_empty() {
            title = written.title;
        }
        if body.is_empty() {
            body = written.body;
        }
    }
    let report = daemon.workspaces.repository(&folder).await;
    let report = report.map_err(|error| unknown(&error))?;
    let hosts = &daemon.code_hosts;
    let there = hosts.find(&folder, report.as_ref(), &cwd).await;
    let there = there.map_err(|error| unknown(&error))?;
    let sent = git::send_for_request(&folder, base, daemon.workspaces.all_worktrees()).await?;
    let new = NewRequest {
        title,
        body,
        base: sent.base,
        head: sent.branch,
    };
    let opened = hosts.open(&there, &new).await;
    opened.map_err(|error| unknown(&error))
}

async fn merge(
    daemon: &Arc<Daemon>,
    request: CheckoutPrMergeRequest,
    by: Looker,
) -> CheckoutPrMergeResponse {
    let method = match request.merge_method {
        MergeMethod::Merge => Method::Merge,
        MergeMethod::Squash => Method::Squash,
        MergeMethod::Rebase => Method::Rebase,
    };
    let error = change(daemon, &request.cwd, by, "merge", Ok(Action::Merge(method))).await;
    CheckoutPrMergeResponse {
        r#type: Default::default(),
        payload: CheckoutPrMergeResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}

async fn merge_later(
    daemon: &Arc<Daemon>,
    request: CheckoutForgeSetAutoMergeRequest,
    by: Looker,
) -> CheckoutForgeSetAutoMergeResponse {
    let action = match (request.enabled, request.merge_method) {
        (true, Some(method)) => Ok(Action::MergeWhenReady(match method {
            ForgeMethod::Merge => Method::Merge,
            ForgeMethod::Squash => Method::Squash,
            ForgeMethod::Rebase => Method::Rebase,
        })),
        (true, None) => Err("mergeMethod is required when enabling auto-merge"),
        (false, None) => Ok(Action::DoNotMerge),
        (false, Some(_)) => Err("mergeMethod is not allowed when disabling auto-merge"),
    };
    let error = change(daemon, &request.cwd, by, "auto-merge", action).await;
    CheckoutForgeSetAutoMergeResponse {
        r#type: Default::default(),
        payload: CheckoutForgeSetAutoMergeResponsePayload {
            cwd: request.cwd,
            enabled: request.enabled,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}

fn renamed(request: CheckoutGithubSetAutoMergeRequest) -> CheckoutForgeSetAutoMergeRequest {
    CheckoutForgeSetAutoMergeRequest {
        r#type: Default::default(),
        cwd: request.cwd,
        enabled: request.enabled,
        merge_method: request.merge_method.map(|method| match method {
            GithubMethod::Merge => ForgeMethod::Merge,
            GithubMethod::Squash => ForgeMethod::Squash,
            GithubMethod::Rebase => ForgeMethod::Rebase,
        }),
        request_id: request.request_id,
    }
}

/// Does something to the pull request of a folder. As in Paseo, a request without a sense only fails if there is a
/// pull request.
async fn change(
    daemon: &Arc<Daemon>,
    cwd: &str,
    by: Looker,
    purpose: &'static str,
    action: Result<Action, &'static str>,
) -> Option<WireError> {
    let work = act_on_request(Arc::clone(daemon), cwd.to_owned(), purpose, action);
    let done = finish(daemon, cwd, by, work).await;
    if done.is_ok() {
        ask_again(daemon, cwd).await;
    }
    done.err()
}

async fn act_on_request(
    daemon: Arc<Daemon>,
    cwd: String,
    purpose: &'static str,
    action: Result<Action, &'static str>,
) -> Result<(), WireError> {
    let not_allowed = |reason: NotAllowed| unknown(&reason);
    let folder = daemon.workspaces.absolute(&cwd);
    let report = daemon.workspaces.repository(&folder).await;
    let report = report.map_err(|error| unknown(&error))?;
    let hosts = &daemon.code_hosts;
    let request = match &report {
        // What was known a moment ago is not enough to merge something.
        Some(report) => hosts.ask_again(&folder, report).await.pull_request,
        None => None,
    };
    let current = Current::new(request, purpose).map_err(not_allowed)?;
    let there = hosts.find(&folder, report.as_ref(), &cwd).await;
    let there = there.map_err(|error| unknown(&error))?;
    let action = action.map_err(|reason| unknown(&reason))?;
    let allowed = current.allow(action).map_err(not_allowed)?;
    let done = hosts.act(&there, allowed).await;
    done.map_err(|error| unknown(&error))
}
