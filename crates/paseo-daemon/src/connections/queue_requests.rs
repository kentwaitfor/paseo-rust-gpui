//! Requests about messages that wait for an agent.

use paseo_core::agents::Visibility;
use paseo_core::agents::letters::{Event, From, Sender};
use paseo_protocol::{
    ActiveTurnBehavior, AgentQueueMissReason, AgentQueuePromoteRequestMessage,
    AgentQueuePromoteResponseMessage, AgentQueuePromoteResponseMessagePayload,
    AgentQueueWithdrawRequestMessage, AgentQueueWithdrawResponseMessage,
    AgentQueueWithdrawResponseMessagePayload, QueuedAgentMessagePayload,
    QueuedAgentMessagePayloadState, QueuedMessageSender, QueuedMessageSenderAgentMessage,
    QueuedMessageSenderAgentNotification, QueuedMessageSenderAgentNotificationEvent,
    QueuedMessageSenderChangeRequestUpdate, QueuedMessageSenderUser, SessionOutboundMessage,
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
pub async fn there(daemon: &Daemon, id: &str) -> Result<(), String> {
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
        sender: sender(message.sender),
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

/// Who wrote a waiting message, as clients see it. Clients spell the kinds differently from the
/// saved form, so no text is carried over from there.
fn sender(sender: Option<Sender>) -> QueuedMessageSender {
    let given = |text: Option<String>| text.filter(|text| !text.is_empty());
    match sender {
        Some(Sender::Agent(From {
            agent,
            server,
            title,
        })) => QueuedMessageSender::AgentMessage(Box::new(QueuedMessageSenderAgentMessage {
            kind: Default::default(),
            agent_id: agent,
            server_id: given(server),
            title: given(title),
        })),
        Some(Sender::Notice(
            From {
                agent,
                server,
                title,
            },
            event,
        )) => {
            QueuedMessageSender::AgentNotification(Box::new(QueuedMessageSenderAgentNotification {
                kind: Default::default(),
                agent_id: agent,
                server_id: given(server),
                title: given(title),
                event: match event {
                    Event::Finished => QueuedMessageSenderAgentNotificationEvent::Finished,
                    Event::Failed => QueuedMessageSenderAgentNotificationEvent::Errored,
                    Event::NeedsPermission => {
                        QueuedMessageSenderAgentNotificationEvent::PermissionRequired
                    }
                    Event::Closed => QueuedMessageSenderAgentNotificationEvent::Closed,
                },
            }))
        }
        Some(Sender::ChangeRequest(url)) => QueuedMessageSender::ChangeRequestUpdate(Box::new(
            QueuedMessageSenderChangeRequestUpdate {
                kind: Default::default(),
                url,
            },
        )),
        // What a schedule says never waits.
        None | Some(Sender::Schedule) => {
            QueuedMessageSender::User(Box::new(QueuedMessageSenderUser {
                kind: Default::default(),
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn seen(who: Option<Sender>) -> Value {
        serde_json::to_value(sender(who)).unwrap()
    }

    fn from(server: Option<&str>, title: Option<&str>) -> From {
        From {
            agent: "a1".into(),
            server: server.map(str::to_owned),
            title: title.map(str::to_owned),
        }
    }

    #[test]
    fn clients_see_who_wrote_a_waiting_message() {
        let user = json!({ "kind": "user" });
        assert_eq!(seen(None), user);
        assert_eq!(seen(Some(Sender::Schedule)), user);
        assert_eq!(
            seen(Some(Sender::Agent(from(Some("s1"), Some("Notes"))))),
            json!({ "kind": "agent_message", "agentId": "a1", "serverId": "s1", "title": "Notes" })
        );
        assert_eq!(
            seen(Some(Sender::Agent(from(Some(""), Some(""))))),
            json!({ "kind": "agent_message", "agentId": "a1" })
        );
        for event in Event::ALL {
            assert_eq!(
                seen(Some(Sender::Notice(from(None, Some("Notes")), event))),
                json!({
                    "kind": "agent_notification", "agentId": "a1", "title": "Notes",
                    "event": event.name(),
                })
            );
        }
        let url = "https://example.com/pull/1";
        assert_eq!(
            seen(Some(Sender::ChangeRequest(url.into()))),
            json!({ "kind": "change_request_update", "url": url })
        );
    }
}
