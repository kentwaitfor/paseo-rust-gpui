//! Requests about messages that wait for an agent.

use paseo_core::agents::Visibility;
use paseo_protocol::{
    ActiveTurnBehavior, AgentQueueMissReason, AgentQueuePromoteRequestMessage,
    AgentQueuePromoteResponseMessage, AgentQueuePromoteResponseMessagePayload,
    AgentQueueWithdrawRequestMessage, AgentQueueWithdrawResponseMessage,
    AgentQueueWithdrawResponseMessagePayload, QueuedAgentMessagePayload,
    QueuedAgentMessagePayloadState, QueuedMessageSender, QueuedMessageSenderUser,
    SessionOutboundMessage,
};

use super::{Daemon, agent_requests};
use crate::adapters::storage::Listed;
use crate::agents::{NotWaiting, When};

/// Takes a waiting message back.
pub async fn withdraw(
    daemon: &Daemon,
    request: AgentQueueWithdrawRequestMessage,
) -> SessionOutboundMessage {
    let taken = async {
        there(daemon, &request.agent_id).await?;
        let taken = daemon
            .agents
            .withdraw(&request.agent_id, &request.message_id);
        taken.await.map_err(|error| error.to_string())
    };
    let (item, reason, error) = match taken.await {
        Ok(Ok(message)) => (Some(waiting(message)), None, None),
        Ok(Err(why)) => (None, Some(missed(why)), None),
        Err(error) => (None, None, Some(error)),
    };
    let payload = AgentQueueWithdrawResponseMessagePayload {
        request_id: request.request_id,
        agent_id: request.agent_id,
        message_id: request.message_id,
        withdrawn: item.is_some(),
        item: Some(item),
        reason: Some(reason),
        error,
    };
    SessionOutboundMessage::AgentQueueWithdrawResponse(Box::new(
        AgentQueueWithdrawResponseMessage {
            r#type: Default::default(),
            payload,
        },
    ))
}

/// Delivers a waiting message, and those before it, now.
pub async fn promote(
    daemon: &Daemon,
    request: AgentQueuePromoteRequestMessage,
) -> SessionOutboundMessage {
    let when = match request.active_turn_behavior {
        ActiveTurnBehavior::Steer => When::Now,
        ActiveTurnBehavior::Interrupt => When::Instead,
    };
    let sent = async {
        there(daemon, &request.agent_id).await?;
        let sent = daemon
            .agents
            .hurry(&request.agent_id, &request.message_id, when);
        sent.await.map_err(|error| error.to_string())
    };
    let (dispatched_ids, reason, error) = match sent.await {
        Ok(Ok(ids)) => (Some(ids), None, None),
        Ok(Err(why)) => (None, Some(missed(why)), None),
        Err(error) => (None, None, Some(error)),
    };
    let payload = AgentQueuePromoteResponseMessagePayload {
        request_id: request.request_id,
        agent_id: request.agent_id,
        message_id: request.message_id,
        promoted: dispatched_ids.is_some(),
        dispatched_ids,
        reason: Some(reason),
        error,
    };
    SessionOutboundMessage::AgentQueuePromoteResponse(Box::new(AgentQueuePromoteResponseMessage {
        r#type: Default::default(),
        payload,
    }))
}

/// Messages wait for agents that the user sees and that are not archived.
async fn there(daemon: &Daemon, id: &str) -> Result<(), String> {
    let agent = daemon.agents.get(id).await.ok();
    match agent.filter(|agent| agent.visibility != Visibility::Internal) {
        None => Err(format!("Unknown agent '{id}'")),
        Some(agent) if agent.archived_at.is_some() => Err(format!("Agent is archived: {id}")),
        Some(_) => Ok(()),
    }
}

fn missed(why: NotWaiting) -> AgentQueueMissReason {
    match why {
        NotWaiting::Unknown => AgentQueueMissReason::NotFound,
        NotWaiting::Leaving => AgentQueueMissReason::AlreadyDispatching,
    }
}

/// A waiting message as clients see it.
pub fn waiting(message: Listed) -> QueuedAgentMessagePayload {
    QueuedAgentMessagePayload {
        id: message.id,
        seq: message.seq,
        enqueued_at: message.since,
        text: message.text,
        attachments: agent_requests::attachments(message.attached),
        sender: message
            .sender
            .and_then(|sender| serde_json::from_value(sender.to_json()?).ok())
            .unwrap_or_else(|| {
                QueuedMessageSender::User(Box::new(QueuedMessageSenderUser {
                    kind: Default::default(),
                }))
            }),
        held: message.held,
        state: if message.leaving {
            QueuedAgentMessagePayloadState::Dispatching
        } else {
            QueuedAgentMessagePayloadState::Queued
        },
        provider_switch: (message.target)
            .and_then(|target| super::describe_agent::same_form(&target).ok()),
    }
}
