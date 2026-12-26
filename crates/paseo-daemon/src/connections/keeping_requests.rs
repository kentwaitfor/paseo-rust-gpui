//! Answers to requests that name, archive, bring back and delete agents.

use std::sync::Arc;

use futures_util::StreamExt;
use paseo_core::agents::Status;
use paseo_protocol::{
    AgentArchivedMessage, AgentArchivedMessagePayload, AgentDeletedMessage,
    AgentDeletedMessagePayload, AgentDetachRequestMessage, AgentDetachResponseMessage,
    AgentMetadataUpdateRequest, AgentMetadataUpdateResponse, AgentMetadataUpdateResponsePayload,
    AgentUnarchiveRequestMessage, AgentUnarchiveResponseMessage,
    AgentUnarchiveResponseMessagePayload, ArchiveAgentRequestMessage, CloseItemsRequestMessage,
    CloseItemsResponse, CloseItemsResponsePayload, CloseItemsResponsePayloadAgentsItem,
    CloseItemsResponsePayloadFailedAgentsItem, CloseItemsResponsePayloadTerminalsItem, DaemonFrame,
    DeleteAgentRequestMessage, RefreshAgentRequestMessage, SessionOutboundMessage as Answer,
    SetAgentModeResponseMessagePayload as Payload, UpdateAgentRequestMessage,
    UpdateAgentResponseMessage,
};
use paseo_terminals::Id;
use serde_json::{Map, Value};

use super::outbox::Outbox;
use super::server_info::status;
use super::{Daemon, recoveries};
use crate::agents::{AgentError, Refreshed};

/// Agents that one request archives at the same time.
const AT_ONCE: usize = 5;

pub async fn archive(
    daemon: &Daemon,
    request: ArchiveAgentRequestMessage,
    outbox: &Outbox,
) -> Result<Answer, AgentError> {
    let archived_at = close(daemon, &request.agent_id, outbox).await?;
    Ok(Answer::AgentArchived(Box::new(AgentArchivedMessage {
        r#type: Default::default(),
        payload: AgentArchivedMessagePayload {
            agent_id: request.agent_id,
            archived_at,
            request_id: request.request_id,
        },
    })))
}

/// Archives an agent, and then tells the client once more how it is, as Paseo does.
async fn close(daemon: &Daemon, id: &str, outbox: &Outbox) -> Result<String, AgentError> {
    let at = daemon.agents.archive(id).await?;
    outbox.as_saved(daemon.agents.get(id).await?.into());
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
pub async fn close_all(
    daemon: &Daemon,
    request: CloseItemsRequestMessage,
    outbox: &Outbox,
) -> Answer {
    let ids = request.agent_ids.unwrap_or_default();
    let closing = ids.into_iter().map(|id| async move {
        let closed = close(daemon, &id, outbox).await;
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
    // One that is gone already counts as closed too.
    let terminals = request.terminal_ids.unwrap_or_default().into_iter();
    let terminals = terminals.map(|terminal_id| {
        daemon.terminals.kill(&Id::new(&terminal_id));
        CloseItemsResponsePayloadTerminalsItem {
            terminal_id,
            success: true,
        }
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

/// Changes the notes that others keep on an agent.
pub async fn note(daemon: &Daemon, request: AgentMetadataUpdateRequest) -> Answer {
    let patch = request.patch.into_iter().collect();
    let (metadata, error) = match daemon.agents.note(&request.agent_id, &patch).await {
        Ok(notes) => (Some(notes.into_iter().collect()), None),
        Err(error) => (None, Some(error.to_string())),
    };
    Answer::AgentMetadataUpdateResponse(Box::new(AgentMetadataUpdateResponse {
        r#type: Default::default(),
        payload: AgentMetadataUpdateResponsePayload {
            request_id: request.request_id,
            agent_id: request.agent_id,
            accepted: error.is_none(),
            metadata,
            error,
        },
    }))
}

pub async fn detach(
    daemon: &Daemon,
    request: AgentDetachRequestMessage,
    outbox: &Outbox,
) -> Answer {
    let made = daemon.agents.detach(&request.agent_id).await;
    if made.is_ok()
        && let Ok(agent) = daemon.agents.get(&request.agent_id).await
        && agent.status() == Status::Closed
    {
        outbox.as_saved(agent.into());
    }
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

/// Clients before 0.1.105 have no request of their own to bring a workspace back. They ask for one
/// of its agents.
async fn restore(daemon: &Arc<Daemon>, agent: &str, outbox: &Outbox) -> Result<(), AgentError> {
    let (visit, _) = outbox.session.seen();
    if !visit
        .app_version
        .is_some_and(|version| is_older(&version, [0, 1, 105]))
    {
        return Ok(());
    }
    let Ok(Some(workspace)) = daemon.agents.get(agent).await.map(|one| one.workspace_id) else {
        return Ok(());
    };
    if recoveries::way(daemon, &workspace).await.is_err() {
        return Ok(());
    }
    let back = recoveries::bring_back(daemon, &workspace).await;
    back.map_err(std::io::Error::other)?;
    Ok(())
}

/// Whether a version such as "0.1.104-beta.2" comes before another. The part after "-" does not
/// count.
fn is_older(version: &str, than: [u64; 3]) -> bool {
    let numbers = version.split('-').next().unwrap_or_default().split('.');
    let mut numbers = numbers.map(|number| number.parse().unwrap_or(0));
    than.map(|_| numbers.next().unwrap_or(0)) < than
}

/// Opens an agent's conversation anew.
pub async fn refresh(
    daemon: &Arc<Daemon>,
    request: RefreshAgentRequestMessage,
    outbox: &Outbox,
) -> Result<DaemonFrame, String> {
    let refreshed = match restore(daemon, &request.agent_id, outbox).await {
        Ok(()) => daemon.agents.refresh(&request.agent_id).await,
        Err(error) => Err(error),
    };
    match refreshed {
        Ok(Refreshed { rows, diverged }) => {
            let fields: [(&str, Value); 3] = [
                ("agentId", request.agent_id.into()),
                ("requestId", request.request_id.into()),
                ("timelineSize", rows.into()),
            ];
            let diverged = diverged.then(|| ("historyDiverged", true.into()));
            let fields = fields.into_iter().chain(diverged);
            let fields = fields.map(|(name, value)| (name.to_owned(), value));
            Ok(status("agent_refreshed", fields.collect()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_by_their_numbers() {
        let older = |version| is_older(version, [0, 1, 105]);
        assert!(older("0.1.104") && older("0.1.104-beta.2") && older("0.1") && older("0.0.200"));
        assert!(!older("0.1.105-beta.1") && !older("0.1.105") && !older("0.2") && !older("1"));
    }
}
