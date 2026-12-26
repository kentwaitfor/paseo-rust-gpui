//! Answers to requests. Each area has a file of its own, and takes the requests that it knows.

pub use git::{describe_pull_request, status_of};

use std::sync::Arc;

use paseo_protocol::{
    DaemonFrame, DecodeError, RpcErrorMessage, RpcErrorMessagePayload,
    SessionEventsSetSubscriptionResponse, SessionEventsSetSubscriptionResponsePayload,
    SessionInboundMessage as Request, SessionOutboundMessage,
};
use serde_json::{Map, Value};

use super::agent_requests::ListError;
use super::lists::{self, List};
use super::outbox::Outbox;
use super::server_info::{PASEO_VERSION, session, status};
use super::{Daemon, subscription_id};
use crate::agents::AgentError;
use crate::terminal_worker::Newer;

mod agents;
mod daemon;
mod files;
mod git;
mod providers;
mod schedules;
mod terminals;
mod workspaces;

pub use git::worktree;
pub use terminals::typed;
pub use workspaces::{fetch_workspaces, first as first_workspaces, wanted};

/// What the client gets for a request.
pub enum Reply {
    Message(SessionOutboundMessage),
    Frame(DaemonFrame),
    /// It got its answer already, or gets none.
    Nothing,
}

impl From<SessionOutboundMessage> for Reply {
    fn from(message: SessionOutboundMessage) -> Self {
        Self::Message(message)
    }
}

impl From<Option<SessionOutboundMessage>> for Reply {
    fn from(message: Option<SessionOutboundMessage>) -> Self {
        message.map_or(Self::Nothing, Self::Message)
    }
}

impl From<DaemonFrame> for Reply {
    fn from(frame: DaemonFrame) -> Self {
        Self::Frame(frame)
    }
}

/// Answers one request into `outbox`. `text` is the request as it came, for the answer to one
/// that the daemon cannot do.
pub async fn answer(daemon: &Arc<Daemon>, request: Request, text: &str, outbox: &Outbox) {
    match reply(daemon, request, text, outbox).await {
        Ok(Reply::Message(message)) => outbox.send(message).await,
        Ok(Reply::Frame(frame)) => outbox.frame(frame).await,
        Ok(Reply::Nothing) => {}
        Err(request) if is_forgotten(&request) => {}
        Err(_) => outbox.frame(unknown(text)).await,
    }
}

/// Requests that are still in the protocol, but that Paseo has no code for. It never answers them.
fn is_forgotten(request: &Request) -> bool {
    matches!(
        request,
        Request::ChatCreate(_)
            | Request::ChatList(_)
            | Request::ChatInspect(_)
            | Request::ChatDelete(_)
            | Request::ChatPost(_)
            | Request::ChatRead(_)
            | Request::ChatWait(_)
            | Request::LoopRun(_)
            | Request::LoopList(_)
            | Request::LoopInspect(_)
            | Request::LoopLogs(_)
            | Request::LoopStop(_)
    )
}

/// Asks one area after the other. Gives the request back if none of them knows it.
async fn reply(
    daemon: &Arc<Daemon>,
    request: Request,
    text: &str,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    macro_rules! ask {
        ($request:expr, $area:ident) => {
            match $area::answer(daemon, $request, text, outbox).await {
                Ok(reply) => return Ok(reply),
                Err(request) => request,
            }
        };
    }
    let request = ask!(request, agents);
    let request = ask!(request, workspaces);
    let request = ask!(request, providers);
    let request = ask!(request, files);
    let request = ask!(request, git);
    let request = ask!(request, terminals);
    let request = ask!(request, schedules);
    daemon::answer(daemon, request, text, outbox).await
}

/// The answer, or that the daemon cannot do a part of the request yet.
fn unless_missing<T: Into<Reply>>(text: &str, answered: Result<T, &'static str>) -> Reply {
    match answered {
        Ok(answer) => answer.into(),
        Err(missing) => {
            let error = format!("This daemon cannot {missing} yet");
            failed(text, "unsupported", error).into()
        }
    }
}

/// Answers a list, or says why not. Old clients can leave a list without an answer.
pub async fn list(daemon: &Daemon, list: List, text: &str, outbox: &Outbox) -> Option<DaemonFrame> {
    // Paseo says more only if the client chose the order.
    let sorted = matches!(&list, List::Agents(request)
        if request.sort.as_ref().is_some_and(|sort| !sort.is_empty()));
    if let Err(refusal) = subscription_id::allow(outbox.form, list.named()) {
        return Some(not_done(text, &refusal.to_string()));
    }
    Some(match lists::answer(daemon, list, outbox).await {
        Ok(answer) => session(answer?),
        Err(ListError::Cursor(error)) if sorted => {
            let error = format!("Failed to fetch agents: {error}");
            failed(text, "invalid_cursor", error)
        }
        Err(ListError::Old(error)) => not_done(text, &error.to_string()),
        Err(error) => refused(text, error),
    })
}

fn refused(text: &str, error: ListError) -> DaemonFrame {
    let code = match error {
        ListError::Invalid(_) => "invalid_request",
        ListError::Old(_) => "handler_error",
        ListError::Cursor(_) => "invalid_cursor",
        ListError::Terminals(_) if !has_request_id(text) => {
            let message = Value::String(error.to_string());
            return status("error", Map::from_iter([("message".to_owned(), message)]));
        }
        ListError::Terminals(_) => Newer::CODE,
    };
    failed(text, code, error.to_string())
}

fn has_request_id(text: &str) -> bool {
    request_of(text).is_some_and(|(id, _)| !id.is_empty())
}

/// Changes what the client hears about. This happens before the next message is read, so a client
/// may ask to follow an agent and give it work without waiting in between.
///
/// Returns the request if it still has to be answered.
pub async fn subscribe(request: Request, text: &str, outbox: &Outbox) -> Option<Request> {
    let list = match request {
        Request::FetchAgentsRequest(request) => List::Agents(request),
        Request::FetchWorkspacesRequest(request) => List::Workspaces(request),
        Request::ProjectListRequest(request) => List::Projects(request),
        Request::AgentQueueSyncRequest(request) => List::Queue(request),
        Request::WorkspaceArchiveSyncRequest(request) => List::ArchivedWorkspaces(request),
        Request::AgentArchiveSyncRequest(request) => List::ArchivedAgents(request),
        Request::AgentTimelineSetSubscriptionRequest(request) => List::Timelines(request),
        Request::SessionEventsSetSubscriptionRequest(request) => {
            let id = uuid::Uuid::new_v4().to_string();
            let notifies = request.notifications == Some(true);
            outbox.follow_events(id.clone(), request.events, notifies);
            let answer = SessionEventsSetSubscriptionResponse {
                r#type: Default::default(),
                payload: SessionEventsSetSubscriptionResponsePayload {
                    request_id: request.request_id,
                    subscription_id: Some(id),
                },
            };
            outbox
                .send(
                    SessionOutboundMessage::SessionEventsSetSubscriptionResponse(Box::new(answer)),
                )
                .await;
            return None;
        }
        Request::CreationSubscribeRequest(request) => List::Creation(request),
        Request::WorkspaceSetupSubscribeRequest(request) => List::Setup(request),
        Request::ProviderInstallationUpdateSubscribeRequest(request) => List::Program(request),
        Request::WorkspaceLabelListRequest(request) => List::Labels(request),
        Request::DaemonClientsListRequest(request) => List::Clients(request),
        Request::SubscriptionReleaseRequest(request) => List::Release(request),
        Request::SubscribeTerminalsRequest(request) => {
            let is_modern = outbox.form.old.is_none();
            let no_id = request.request_id.as_ref().is_none_or(String::is_empty);
            let error = if is_modern && no_id {
                terminals::NEEDS_REQUEST_ID
            } else if request
                .cwd
                .as_ref()
                .is_some_and(|cwd| !cwd.starts_with('/'))
            {
                terminals::NOT_WHOLE
            } else {
                outbox.list(List::Terminals(request), text.to_owned()).await;
                return None;
            };
            if request.request_id.is_some() {
                outbox.frame(not_done(text, error)).await;
            }
            outbox.log(&format!("Error: {error}")).await;
            return None;
        }
        Request::UnsubscribeTerminalsRequest(_) if outbox.form.old.is_none() => {
            let error = terminals::NEEDS_NAME;
            outbox.log(&format!("Error: {error}")).await;
            return None;
        }
        Request::UnsubscribeTerminalsRequest(request) => List::LeaveTerminals(request),
        request => return Some(request),
    };
    outbox.list(list, text.to_owned()).await;
    None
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

/// The answer to a request that went wrong, if it has no other way to say so.
fn broken(text: &str, error: &AgentError) -> DaemonFrame {
    not_done(text, &error.to_string())
}

fn not_done(text: &str, error: &str) -> DaemonFrame {
    failed(text, "handler_error", format!("Request failed: {error}"))
}

fn failed(text: &str, code: &str, error: String) -> DaemonFrame {
    let (request_id, request_type) = request_of(text).unwrap_or_default();
    rpc_error(request_id, request_type, code, error)
}

fn rpc_error(
    request_id: String,
    request_type: Option<String>,
    code: &str,
    error: String,
) -> DaemonFrame {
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

/// The answer to a request that the client has no right to make. `None` for messages that have no
/// answer.
pub fn denied(request: &Request) -> Option<DaemonFrame> {
    let request = serde_json::to_value(request).ok()?;
    let request_id = request.get("requestId")?.as_str()?;
    let kind = request.get("type")?.as_str()?;
    let code = match kind.starts_with("hosts.") {
        true => "permission_denied",
        false => "access_denied",
    };
    let error = format!("Session is not authorized for {kind}");
    Some(rpc_error(request_id.into(), Some(kind.into()), code, error))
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
