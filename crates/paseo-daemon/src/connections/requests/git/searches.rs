//! Requests that search the issues and pull requests of a repository.

use paseo_core::pull_requests::Access;
use paseo_core::remotes::HostKind;
use paseo_core::tickets::{Kind, Ticket};
use paseo_protocol::{
    ForgeSearchKind, ForgeSearchRequest, ForgeSearchResponse, ForgeSearchResponsePayload,
    GitHubSearchRequest, GitHubSearchResponse, GitHubSearchResponsePayload,
    SessionInboundMessage as Request, SessionOutboundMessage as Answer,
};
use serde_json::{Value, json};

use super::Reply;
use super::pull_request_details::{there, why_no_access};
use crate::code_hosts::{Failure, There};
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
            describe(found.await, there.kind(), "change_request")
        }
        Err(_) => Found {
            items: vec![],
            auth_state: why_no_access(Access::NoRemote),
            error: None,
        },
    };
    ForgeSearchResponse {
        r#type: Default::default(),
        payload: ForgeSearchResponsePayload {
            items: found.items,
            auth_state: Some(found.auth_state.into()),
            error: found.error,
            request_id: request.request_id,
        },
    }
}

async fn search_github(daemon: &Daemon, request: GitHubSearchRequest) -> GitHubSearchResponse {
    let there = match there(daemon, &request.cwd).await {
        Ok(there) if there.kind() == HostKind::GitHub => there,
        _ => There::github(&daemon.workspaces.absolute(&request.cwd)),
    };
    let kinds = kinds(request.kinds);
    let hosts = &daemon.code_hosts;
    let found = hosts.tickets(&there, &kinds, &request.query, request.limit);
    let found = found.await;
    let can_ask = found.is_ok();
    let found = describe(found, HostKind::GitHub, "pr");
    GitHubSearchResponse {
        r#type: Default::default(),
        payload: GitHubSearchResponsePayload {
            items: found.items,
            features_enabled: Some(can_ask),
            auth_state: Some(found.auth_state.into()),
            github_features_enabled: Some(can_ask),
            error: found.error,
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

struct Found {
    items: Vec<Value>,
    auth_state: &'static str,
    error: Option<String>,
}

/// `pull_request` is what the client calls one.
fn describe(
    found: Result<Vec<Ticket>, Failure>,
    host: HostKind,
    pull_request: &'static str,
) -> Found {
    match found {
        Ok(found) => Found {
            items: found
                .into_iter()
                .map(|one| describe_one(one, host, pull_request))
                .collect(),
            auth_state: "authenticated",
            error: None,
        },
        Err(failure) => Found {
            items: vec![],
            auth_state: failure.no_access().map_or("error", why_no_access),
            // As in Paseo, a client has words of its own for a sign-in that is missing.
            error: failure.no_access().is_none().then(|| failure.to_string()),
        },
    }
}

fn describe_one(one: Ticket, host: HostKind, pull_request: &str) -> Value {
    let kind = match one.kind() {
        Kind::Issue => "issue",
        Kind::PullRequest => pull_request,
    };
    let (base, head) = one.branches.map(|it| (it.base, it.head)).unzip();
    let mut item = json!({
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
        "forge": host.id(),
    });
    if let Some(project) = one.project {
        item["projectPath"] = json!(project.to_string());
    }
    item
}
