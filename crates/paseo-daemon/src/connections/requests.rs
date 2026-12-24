//! Answers to requests.

use std::collections::BTreeSet;

use paseo_protocol::{
    DaemonFrame, DecodeError, FetchAgentsRequestMessage, FetchWorkspacesRequestMessage,
    FetchWorkspacesResponseMessage, FetchWorkspacesResponseMessagePayload,
    FetchWorkspacesResponseMessagePayloadPageInfo, OpenProjectRequest, OpenProjectResponseMessage,
    OpenProjectResponseMessagePayload, OpenProjectResponseMessagePayloadErrorCode, RpcErrorMessage,
    RpcErrorMessagePayload, SessionInboundMessage as Request, SessionOutboundMessage,
    SetAgentTimelineSubscriptionResponseMessage,
    SetAgentTimelineSubscriptionResponseMessagePayload, SubscriptionReleaseResponse,
    SubscriptionReleaseResponsePayload,
};
use serde_json::{Map, Value};

use super::agent_requests::ListError;
use super::outbox::Outbox;
use super::server_info::{self, PASEO_VERSION, session, status};
use super::{Daemon, agent_requests, describe, provider_requests};
use crate::lifecycle::Notice;
use crate::workspaces::{Filter, OpenError};

/// Answers one request into `outbox`. `text` is the request as it came, for the answer to one
/// that the daemon cannot do.
pub async fn answer(daemon: &Daemon, task: Task, text: &str, outbox: &Outbox) {
    let answered = match task {
        Task::Agents(request, subscription) => {
            match agent_requests::list(daemon, *request, subscription).await {
                Ok(list) => Ok(list),
                Err(ListError::Missing(missing)) => Err(missing),
                Err(ListError::Cursor(error)) => {
                    let error = format!("Failed to fetch agents: {error}");
                    return outbox.frame(failed(text, "invalid_cursor", error)).await;
                }
            }
        }
        Task::Workspaces(request, subscription) => fetch_workspaces(daemon, *request, subscription)
            .await
            .map(|found| SessionOutboundMessage::FetchWorkspacesResponse(Box::new(found))),
        Task::Other(request) => match request {
            Request::OpenProjectRequest(request) => {
                Ok(SessionOutboundMessage::OpenProjectResponse(Box::new(
                    open_project(daemon, *request).await,
                )))
            }
            Request::AgentCreateRequest(request) => {
                agent_requests::create(daemon, *request, outbox).await
            }
            Request::WorkspaceCreateRequest(request) => {
                agent_requests::create_workspace(daemon, *request, outbox).await
            }
            Request::ListProviderModelsRequest(request) => {
                Ok(provider_requests::models(daemon, *request).await)
            }
            Request::ListProviderModesRequest(request) => {
                Ok(provider_requests::modes(daemon, *request).await)
            }
            Request::GetProvidersSnapshotRequest(request) => {
                Ok(provider_requests::list(daemon, *request, outbox.form).await)
            }
            Request::SendAgentMessageRequest(request) => {
                agent_requests::send(daemon, *request).await
            }
            Request::CancelAgentRequest(request) => {
                match agent_requests::cancel(daemon, *request).await {
                    Some(answer) => Ok(answer),
                    None => return,
                }
            }
            Request::AgentPermissionResponse(request) => {
                match agent_requests::answer(daemon, *request).await {
                    Ok(answer) => Ok(answer),
                    Err(error) => {
                        return outbox.frame(failed(text, "handler_error", error)).await;
                    }
                }
            }
            Request::WaitForFinishRequest(request) => {
                Ok(agent_requests::finish(daemon, *request).await)
            }
            Request::FetchAgentRequest(request) => {
                Ok(agent_requests::fetch(daemon, *request).await)
            }
            Request::FetchAgentTimelineRequest(request) => {
                agent_requests::timeline(daemon, *request).await
            }
            Request::DaemonGetStatusRequest(request) => {
                let providers = request.include_providers != Some(false);
                let details = server_info::details(daemon, request.request_id, providers);
                Ok(SessionOutboundMessage::DaemonGetStatusResponse(Box::new(
                    details,
                )))
            }
            Request::RestartServerRequest(request) => {
                let reason = request.reason.filter(|reason| !reason.trim().is_empty());
                let reason = reason.map(|reason| ("reason", reason));
                outbox
                    .frame(noted(
                        "restart_requested",
                        request.request_id,
                        reason,
                        outbox,
                    ))
                    .await;
                return Notice::Restart.send();
            }
            Request::ShutdownServerRequest(request) => {
                outbox
                    .frame(noted(
                        "shutdown_requested",
                        request.request_id,
                        None,
                        outbox,
                    ))
                    .await;
                return Notice::Stop.send();
            }
            _ => return outbox.frame(unknown(text)).await,
        },
    };
    match answered {
        Ok(answer) => outbox.send(answer).await,
        Err(missing) => {
            let error = format!("This daemon cannot {missing} yet");
            outbox.frame(failed(text, "unsupported", error)).await;
        }
    }
}

/// Tells the client that its request about the daemon itself was heard.
fn noted(
    what: &str,
    request_id: String,
    reason: Option<(&str, String)>,
    outbox: &Outbox,
) -> DaemonFrame {
    let client = ("clientId", outbox.client.to_string());
    let fields = [Some(client), reason, Some(("requestId", request_id))];
    let fields = fields.into_iter().flatten();
    status(
        what,
        fields
            .map(|(name, value)| (name.into(), value.into()))
            .collect(),
    )
}

/// A request that is left after its subscription is in place.
pub enum Task {
    Agents(Box<FetchAgentsRequestMessage>, Option<String>),
    Workspaces(Box<FetchWorkspacesRequestMessage>, Option<String>),
    Other(Request),
}

/// Changes what the client hears about. This happens before the next message is read, so a client
/// may ask to follow an agent and give it work without waiting in between.
///
/// Subscriptions start before the answer is made: something that changes in between is told twice
/// at worst, and never lost.
pub async fn subscribe(request: Request, outbox: &Outbox) -> Option<Task> {
    let new_id = || uuid::Uuid::new_v4().to_string();
    match request {
        Request::FetchAgentsRequest(request) => {
            let wanted = request.subscribe.as_ref();
            let id = wanted.map(|wanted| wanted.subscription_id.clone().unwrap_or_else(new_id));
            if let Some(id) = &id {
                outbox.follow_agents(id.clone());
            }
            Some(Task::Agents(request, id))
        }
        Request::FetchWorkspacesRequest(request) => {
            let follow = request.subscribe.as_ref();
            let id = follow.map(|follow| follow.subscription_id.clone().unwrap_or_else(new_id));
            if let Some(id) = &id {
                outbox.follow_workspaces(id.clone(), wanted(&request));
            }
            Some(Task::Workspaces(request, id))
        }
        Request::AgentTimelineSetSubscriptionRequest(request) if request.cursors.is_none() => {
            let agents: BTreeSet<String> = request.agent_ids.into_iter().collect();
            let id = new_id();
            outbox.follow_timelines(id.clone(), agents.iter().cloned().collect());
            let payload = SetAgentTimelineSubscriptionResponseMessagePayload {
                subscription_id: Some(id),
                agent_ids: agents.into_iter().collect(),
                request_id: request.request_id,
                timelines: None,
                agents: None,
            };
            let answer = SetAgentTimelineSubscriptionResponseMessage {
                r#type: Default::default(),
                payload,
            };
            outbox
                .send(
                    SessionOutboundMessage::AgentTimelineSetSubscriptionResponse(Box::new(answer)),
                )
                .await;
            None
        }
        Request::SubscriptionReleaseRequest(request) => {
            outbox.release(&request.subscription_id);
            let payload = SubscriptionReleaseResponsePayload {
                request_id: request.request_id,
                subscription_id: request.subscription_id,
            };
            let answer = SubscriptionReleaseResponse {
                r#type: Default::default(),
                payload,
            };
            outbox
                .send(SessionOutboundMessage::SubscriptionReleaseResponse(
                    Box::new(answer),
                ))
                .await;
            None
        }
        request => Some(Task::Other(request)),
    }
}

async fn open_project(daemon: &Daemon, request: OpenProjectRequest) -> OpenProjectResponseMessage {
    let (workspace, error, error_code) = match daemon.workspaces.open(&request.cwd).await {
        Ok(entry) => (Some(describe::workspace(entry)), None, None),
        Err(error) => {
            let code = matches!(error, OpenError::NotFound(_)).then_some(Some(
                OpenProjectResponseMessagePayloadErrorCode::DirectoryNotFound,
            ));
            (None, Some(error.to_string()), code)
        }
    };
    OpenProjectResponseMessage {
        r#type: Default::default(),
        payload: OpenProjectResponseMessagePayload {
            request_id: request.request_id,
            workspace,
            error,
            error_code,
        },
    }
}

fn wanted(request: &FetchWorkspacesRequestMessage) -> Filter {
    let filter = request.filter.as_ref();
    let background = request
        .include_background
        .or(filter.and_then(|filter| filter.include_background));
    Filter {
        project: filter.and_then(|filter| filter.project_id.clone()),
        prefix: filter
            .and_then(|filter| filter.id_prefix.clone())
            .unwrap_or_default(),
        background: background == Some(true),
    }
}

/// `Err` names a part of the request that the daemon does not have yet.
async fn fetch_workspaces(
    daemon: &Daemon,
    request: FetchWorkspacesRequestMessage,
    subscription: Option<String>,
) -> Result<FetchWorkspacesResponseMessage, &'static str> {
    let filter = request.filter.as_ref();
    let missing = [
        (request.sync.is_some(), "send only what changed"),
        (
            request.sort.as_ref().is_some_and(|sort| !sort.is_empty()),
            "sort workspaces",
        ),
        (
            request
                .page
                .as_ref()
                .is_some_and(|page| page.cursor.is_some()),
            "continue a list",
        ),
        (
            filter.is_some_and(|f| f.query.is_some() || f.cwd.is_some()),
            "search workspaces",
        ),
    ];
    if let Some((_, name)) = missing.iter().find(|(asked, _)| *asked) {
        return Err(name);
    }
    let limit = request.page.as_ref().map_or(200, |page| page.limit);
    let limit = usize::try_from(limit).unwrap_or(0);
    let (entries, total) = daemon.workspaces.list(&wanted(&request), limit).await;
    let agents = daemon.agents.all(false).await;
    Ok(FetchWorkspacesResponseMessage {
        r#type: Default::default(),
        payload: FetchWorkspacesResponseMessagePayload {
            request_id: request.request_id,
            subscription_id: subscription.map(Some),
            page_info: FetchWorkspacesResponseMessagePayloadPageInfo {
                next_cursor: None,
                prev_cursor: None,
                has_more: total > entries.len(),
                total_count: i64::try_from(total).ok(),
            },
            entries: entries
                .into_iter()
                .map(|entry| describe::listed(entry, &agents))
                .collect(),
            empty_projects: Some(vec![]),
            sync: None,
        },
    })
}

/// The answer to a message that breaks the protocol, or comes from a newer client.
pub fn refuse(text: &str, error: &DecodeError) -> DaemonFrame {
    if request_of(text).is_some() {
        return unknown(text);
    }
    let error = format!("Invalid message: {error}");
    status(
        "error",
        Map::from_iter([("message".to_owned(), Value::String(error))]),
    )
}

fn unknown(text: &str) -> DaemonFrame {
    let error = format!("Unknown request, try upgrading the daemon (currently v{PASEO_VERSION})");
    failed(text, "unknown_schema", error)
}

fn failed(text: &str, code: &str, error: String) -> DaemonFrame {
    let (request_id, request_type) = request_of(text).unwrap_or_default();
    session(SessionOutboundMessage::RpcError(Box::new(
        RpcErrorMessage {
            r#type: Default::default(),
            payload: RpcErrorMessagePayload {
                request_id,
                request_type,
                error,
                code: Some(code.into()),
            },
        },
    )))
}

/// The id and type of a request, even if the rest of it cannot be read.
fn request_of(text: &str) -> Option<(String, Option<String>)> {
    let frame: Value = serde_json::from_str(text).ok()?;
    let message = frame
        .get("message")
        .filter(|_| frame["type"] == "session")?;
    let kind = message
        .get("type")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some((message.get("requestId")?.as_str()?.to_owned(), kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use paseo_protocol::{ClientFrame, decode, encode};

    fn json(reply: &DaemonFrame) -> Value {
        serde_json::from_str(&encode(reply).unwrap()).unwrap()
    }

    #[test]
    fn a_request_the_daemon_does_not_know_gets_an_error_with_its_id() {
        let error = decode::<ClientFrame>("odd").unwrap_err();
        let request = r#"{"type":"session","message":{"type":"new.thing","requestId":"r1"}}"#;
        let reply = json(&refuse(request, &error));
        assert_eq!(reply["message"]["type"], "rpc_error");
        assert_eq!(reply["message"]["payload"]["requestId"], "r1");
        assert_eq!(reply["message"]["payload"]["requestType"], "new.thing");
        assert_eq!(reply["message"]["payload"]["code"], "unknown_schema");
        let reply = json(&failed(request, "unsupported", "not yet".into()));
        assert_eq!(reply["message"]["payload"]["error"], "not yet");
        let reply = json(&refuse(r#"{"type":"nonsense"}"#, &error));
        assert_eq!(reply["message"]["payload"]["status"], "error");
    }
}
