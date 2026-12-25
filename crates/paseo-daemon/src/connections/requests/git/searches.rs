//! Requests that search the issues and pull requests of a repository.

use paseo_core::pull_requests::Access;
use paseo_core::tickets::{Kind, Ticket};
use paseo_protocol::{
    ForgeSearchKind, ForgeSearchRequest, ForgeSearchResponse, ForgeSearchResponsePayload,
    GitHubSearchRequest, GitHubSearchResponse, GitHubSearchResponsePayload,
    SessionInboundMessage as Request, SessionOutboundMessage as Answer,
};
use serde_json::{Value, json};

use super::Reply;
use super::pull_request_details::{there, why_no_access};
use crate::code_hosts::There;
use crate::connections::Daemon;

/// Gives the request back if it is about something else.
pub async fn answer(daemon: &Daemon, request: Request) -> Result<Reply, Request> {
    let answer = match request {
        Request::ForgeSearchRequest(request) => {
            Answer::ForgeSearchResponse(Box::new(search(daemon, *request).await))
        }
        // What older apps say. It is always about GitHub.
        Request::GithubSearchRequest(request) => {
            Answer::GithubSearchResponse(Box::new(search_github(daemon, *request).await))
        }
        other => return Err(other),
    };
    Ok(answer.into())
}

async fn search(daemon: &Daemon, request: ForgeSearchRequest) -> ForgeSearchResponse {
    let found = match there(daemon, &request.cwd).await {
        Ok(there) => {
            let kinds = kinds(request.kinds);
            let hosts = &daemon.code_hosts;
            let found = hosts.tickets(&there, &kinds, &request.query, request.limit);
            found.await
        }
        Err(_) => Err(Access::NoRemote),
    };
    let (items, auth_state) = describe(found, "change_request");
    ForgeSearchResponse {
        r#type: Default::default(),
        payload: ForgeSearchResponsePayload {
            items,
            auth_state: Some(auth_state.into()),
            error: None,
            request_id: request.request_id,
        },
    }
}

async fn search_github(daemon: &Daemon, request: GitHubSearchRequest) -> GitHubSearchResponse {
    let there = match there(daemon, &request.cwd).await {
        Ok(there) => there,
        Err(_) => There::github(&daemon.workspaces.absolute(&request.cwd)),
    };
    let kinds = kinds(request.kinds);
    let hosts = &daemon.code_hosts;
    let found = hosts.tickets(&there, &kinds, &request.query, request.limit);
    let found = found.await;
    let can_ask = found.is_ok();
    let (items, auth_state) = describe(found, "pr");
    GitHubSearchResponse {
        r#type: Default::default(),
        payload: GitHubSearchResponsePayload {
            items,
            features_enabled: Some(can_ask),
            auth_state: Some(auth_state.into()),
            github_features_enabled: Some(can_ask),
            error: None,
            request_id: request.request_id,
        },
    }
}

fn kinds(asked: Option<Vec<ForgeSearchKind>>) -> Vec<Kind> {
    let Some(asked) = asked else {
        return vec![Kind::Issue, Kind::PullRequest];
    };
    let kinds = asked.into_iter().map(|kind| match kind {
        ForgeSearchKind::Issue | ForgeSearchKind::GithubIssue => Kind::Issue,
        ForgeSearchKind::ChangeRequest | ForgeSearchKind::GithubPr | ForgeSearchKind::Pr => {
            Kind::PullRequest
        }
    });
    kinds.collect()
}

/// `pull_request` is what the client calls one.
fn describe(
    found: Result<Vec<Ticket>, Access>,
    pull_request: &'static str,
) -> (Vec<Value>, &'static str) {
    match found {
        Ok(found) => {
            let items = found.into_iter().map(|one| describe_one(one, pull_request));
            (items.collect(), "authenticated")
        }
        Err(access) => (vec![], why_no_access(access)),
    }
}

fn describe_one(one: Ticket, pull_request: &str) -> Value {
    let kind = match one.kind() {
        Kind::Issue => "issue",
        Kind::PullRequest => pull_request,
    };
    let (base, head) = one.branches.map(|it| (it.base, it.head)).unzip();
    json!({
        "kind": kind,
        "number": one.number,
        "title": one.title,
        "url": one.url,
        "state": one.state,
        "body": one.body,
        "labels": one.labels,
        "baseRefName": base,
        "headRefName": head,
        "updatedAt": one.updated_at,
        "forge": "github",
    })
}
