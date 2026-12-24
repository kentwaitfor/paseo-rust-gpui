//! Answers to requests.

use paseo_protocol::{
    DaemonFrame, DecodeError, FetchAgentsRequestMessage, FetchAgentsResponseMessage,
    FetchAgentsResponseMessagePayload, FetchAgentsResponseMessagePayloadPageInfo,
    FetchWorkspacesRequestMessage, FetchWorkspacesResponseMessage,
    FetchWorkspacesResponseMessagePayload, FetchWorkspacesResponseMessagePayloadPageInfo,
    OpenProjectRequest, OpenProjectResponseMessage, OpenProjectResponseMessagePayload,
    OpenProjectResponseMessagePayloadErrorCode, RpcErrorMessage, RpcErrorMessagePayload,
    SessionInboundMessage, SessionOutboundMessage,
};
use serde_json::{Map, Value};

use super::server_info::{PASEO_VERSION, session, status};
use super::{Daemon, describe};
use crate::workspaces::OpenError;

/// `text` is the request as it came, for the answer to one the daemon cannot do.
pub async fn answer(daemon: &Daemon, request: SessionInboundMessage, text: &str) -> DaemonFrame {
    match request {
        SessionInboundMessage::OpenProjectRequest(request) => {
            session(SessionOutboundMessage::OpenProjectResponse(Box::new(
                open_project(daemon, *request).await,
            )))
        }
        SessionInboundMessage::FetchWorkspacesRequest(request) => {
            match fetch_workspaces(daemon, *request).await {
                Ok(found) => session(SessionOutboundMessage::FetchWorkspacesResponse(Box::new(
                    found,
                ))),
                Err(missing) => failed(
                    text,
                    "unsupported",
                    format!("This daemon cannot {missing} yet"),
                ),
            }
        }
        SessionInboundMessage::FetchAgentsRequest(request) => session(
            SessionOutboundMessage::FetchAgentsResponse(Box::new(fetch_agents(*request))),
        ),
        _ => unknown(text),
    }
}

fn fetch_agents(request: FetchAgentsRequestMessage) -> FetchAgentsResponseMessage {
    let subscription = request.subscribe.map(|wanted| {
        wanted
            .subscription_id
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
    });
    FetchAgentsResponseMessage {
        r#type: Default::default(),
        payload: FetchAgentsResponseMessagePayload {
            request_id: request.request_id,
            subscription_id: subscription.map(Some),
            entries: vec![],
            page_info: FetchAgentsResponseMessagePayloadPageInfo {
                next_cursor: None,
                prev_cursor: None,
                has_more: false,
                total_count: Some(0),
            },
            sync: None,
        },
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

/// `Err` names a part of the request that the daemon does not have yet.
async fn fetch_workspaces(
    daemon: &Daemon,
    request: FetchWorkspacesRequestMessage,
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
    let project = filter.and_then(|filter| filter.project_id.as_deref());
    let prefix = filter
        .and_then(|filter| filter.id_prefix.as_deref())
        .unwrap_or_default();
    let background = request
        .include_background
        .or(filter.and_then(|f| f.include_background));
    let limit = request.page.as_ref().map_or(200, |page| page.limit);
    let (entries, total) = daemon
        .workspaces
        .list(
            background == Some(true),
            usize::try_from(limit).unwrap_or(0),
            |workspace| {
                workspace.workspace_id.starts_with(prefix)
                    && project
                        .is_none_or(|project| workspace.project_id.as_deref() == Some(project))
            },
        )
        .await;
    let subscription = request.subscribe.map(|wanted| {
        wanted
            .subscription_id
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
    });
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
            entries: entries.into_iter().map(describe::listed).collect(),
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
