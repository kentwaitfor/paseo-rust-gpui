//! Answers to requests that name, archive, bring back and delete agents.

use futures_util::StreamExt;
use paseo_protocol::{
    AgentArchivedMessage, AgentArchivedMessagePayload, AgentDeletedMessage,
    AgentDeletedMessagePayload, AgentDetachRequestMessage, AgentDetachResponseMessage,
    AgentUnarchiveRequestMessage, AgentUnarchiveResponseMessage,
    AgentUnarchiveResponseMessagePayload, ArchiveAgentRequestMessage, CloseItemsRequestMessage,
    CloseItemsResponse, CloseItemsResponsePayload, CloseItemsResponsePayloadAgentsItem,
    CloseItemsResponsePayloadFailedAgentsItem, CloseItemsResponsePayloadTerminalsItem, DaemonFrame,
    DeleteAgentRequestMessage, RefreshAgentRequestMessage, SessionOutboundMessage as Answer,
    SetAgentModeResponseMessagePayload as Payload, UpdateAgentRequestMessage,
    UpdateAgentResponseMessage,
};
use serde_json::{Map, Value};

use super::Daemon;
use super::outbox::Outbox;
use super::server_info::status;
use crate::agents::AgentError;

/// Agents that one request archives at the same time.
const AT_ONCE: usize = 5;

pub async fn archive(
    daemon: &Daemon,
    request: ArchiveAgentRequestMessage,
) -> Result<Answer, AgentError> {
    let archived_at = close(daemon, &request.agent_id).await?;
    Ok(Answer::AgentArchived(Box::new(AgentArchivedMessage {
        r#type: Default::default(),
        payload: AgentArchivedMessagePayload {
            agent_id: request.agent_id,
            archived_at,
            request_id: request.request_id,
        },
    })))
}

/// Archives an agent, and then says to clients once more how it is, as Paseo does.
async fn close(daemon: &Daemon, id: &str) -> Result<String, AgentError> {
    let at = daemon.agents.archive(id).await?;
    daemon.agents.announce(id).await?;
    Ok(at)
}

pub async fn unarchive(daemon: &Daemon, request: AgentUnarchiveRequestMessage) -> Answer {
    let made = daemon.agents.unarchive(&request.agent_id).await;
    let message = AgentUnarchiveResponseMessage {
        r#type: Default::default(),
        payload: AgentUnarchiveResponseMessagePayload {
            request_id: request.request_id,
            agent_id: request.agent_id,
            error: made.err().map(|error| error.to_string()),
        },
    };
    Answer::AgentUnarchiveResponse(Box::new(message))
}

pub async fn delete(
    daemon: &Daemon,
    request: DeleteAgentRequestMessage,
) -> Result<Answer, AgentError> {
    daemon.agents.delete(&request.agent_id).await?;
    Ok(Answer::AgentDeleted(Box::new(AgentDeletedMessage {
        r#type: Default::default(),
        payload: AgentDeletedMessagePayload {
            agent_id: request.agent_id,
            request_id: request.request_id,
        },
    })))
}

/// Archives several agents. One that cannot be archived does not stop the others.
pub async fn close_all(daemon: &Daemon, request: CloseItemsRequestMessage) -> Answer {
    let ids = request.agent_ids.unwrap_or_default();
    let closing = ids.into_iter().map(|id| async move {
        let closed = close(daemon, &id).await;
        (id, closed)
    });
    let closed: Vec<_> = futures_util::stream::iter(closing)
        .buffered(AT_ONCE)
        .collect()
        .await;
    let (mut agents, mut failed) = (vec![], vec![]);
    for (agent_id, closed) in closed {
        match closed {
            Ok(archived_at) => agents.push(CloseItemsResponsePayloadAgentsItem {
                agent_id,
                archived_at,
            }),
            Err(error) => failed.push(CloseItemsResponsePayloadFailedAgentsItem {
                agent_id,
                error: error.to_string(),
            }),
        }
    }
    // This daemon has no terminals yet, so each of them is closed already.
    let terminals = request.terminal_ids.unwrap_or_default().into_iter();
    let terminals = terminals.map(|terminal_id| CloseItemsResponsePayloadTerminalsItem {
        terminal_id,
        success: true,
    });
    Answer::CloseItemsResponse(Box::new(CloseItemsResponse {
        r#type: Default::default(),
        payload: CloseItemsResponsePayload {
            agents,
            failed_agents: Some(failed).filter(|failed| !failed.is_empty()),
            terminals: terminals.collect(),
            request_id: request.request_id,
        },
    }))
}

pub async fn update(
    daemon: &Daemon,
    request: UpdateAgentRequestMessage,
    outbox: &Outbox,
) -> Answer {
    let title = request.name.as_deref().map(str::trim);
    let title = title.filter(|title| !title.is_empty());
    let labels = request.labels.into_iter().flatten();
    let labels: Map<_, _> = labels.map(|(name, value)| (name, value.into())).collect();
    let error = if title.is_none() && labels.is_empty() {
        Some("Nothing to update (provide name and/or labels)".into())
    } else {
        let made = daemon.agents.describe(&request.agent_id, title, &labels);
        let error = made.await.err().map(|error| error.to_string());
        if let Some(error) = &error {
            outbox
                .log(&format!("Failed to update agent: {error}"))
                .await;
        }
        error
    };
    Answer::UpdateAgentResponse(Box::new(UpdateAgentResponseMessage {
        r#type: Default::default(),
        payload: outcome(request.request_id, request.agent_id, error),
    }))
}

pub async fn detach(daemon: &Daemon, request: AgentDetachRequestMessage) -> Answer {
    let made = daemon.agents.detach(&request.agent_id).await;
    let error = made.err().map(|error| error.to_string());
    Answer::AgentDetachResponse(Box::new(AgentDetachResponseMessage {
        r#type: Default::default(),
        payload: outcome(request.request_id, request.agent_id, error),
    }))
}

fn outcome(request_id: String, agent_id: String, error: Option<String>) -> Payload {
    Payload {
        request_id,
        agent_id,
        accepted: error.is_none(),
        error,
        notice: None,
    }
}

/// Opens an agent's conversation anew.
pub async fn refresh(
    daemon: &Daemon,
    request: RefreshAgentRequestMessage,
    outbox: &Outbox,
) -> Result<DaemonFrame, String> {
    match daemon.agents.refresh(&request.agent_id).await {
        Ok(rows) => {
            let fields: [(&str, Value); 3] = [
                ("agentId", request.agent_id.into()),
                ("requestId", request.request_id.into()),
                ("timelineSize", rows.into()),
            ];
            let fields = fields.map(|(name, value)| (name.to_owned(), value));
            Ok(status("agent_refreshed", fields.into_iter().collect()))
        }
        Err(error) => {
            let error = error.to_string();
            outbox
                .log(&format!("Failed to refresh agent: {error}"))
                .await;
            Err(error)
        }
    }
}
