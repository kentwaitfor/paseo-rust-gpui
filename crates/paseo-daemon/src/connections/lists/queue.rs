//! The messages that wait for an agent.

use paseo_core::copies::{Update, Whole};
use paseo_protocol::{
    AgentQueueSyncRequestMessage, AgentQueueSyncResponseMessage,
    AgentQueueSyncResponseMessagePayload, AgentQueueSyncResponseMessagePayloadDelta,
    AgentQueueSyncResponseMessagePayloadSnapshot,
    AgentQueueSyncResponseMessagePayloadSnapshotItemsItem,
    AgentQueueSyncResponseMessagePayloadSnapshotMeta, AgentQueueUpdateMessage,
    AgentQueueUpdateMessagePayload, SessionOutboundMessage, SyncResponseMeta, SyncResponseMetaMode,
    SyncResponseMetaReason, VersionedRemoval,
};

use super::{Lists, number};
use crate::adapters::storage::Listed;
use crate::agents::AgentError;
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, queue_requests, subscription_id};

/// An entry in a queue's list. The hold has a number too, so that a client hears about it.
#[derive(Debug, Clone, PartialEq)]
pub enum Waiting {
    Message(Box<Listed>),
    Held(bool),
}

/// An update to a queue. The first number is the one before it.
pub struct QueueNews(u64, Update<Waiting>);

impl Lists {
    /// What changed in an agent's queue after a number, or all of it.
    async fn queue(
        &self,
        daemon: &Daemon,
        agent: &str,
        after: Result<u64, Whole>,
    ) -> Result<Update<Waiting>, AgentError> {
        let mut queues = self.queues.lock().await;
        let waiting = daemon.agents.waiting(agent).await?;
        let held = Waiting::Held(waiting.iter().any(|message| message.held));
        let messages = waiting.into_iter().map(|message| {
            (
                format!("item:{}", message.id),
                Waiting::Message(Box::new(message)),
            )
        });
        let queue = queues.entry(agent.to_owned()).or_default();
        queue.set_all(std::iter::once(("meta".to_owned(), held)).chain(messages));
        Ok(queue.read(after))
    }

    /// What a client that follows a queue did not hear yet, if there is something.
    pub async fn queue_news(&self, daemon: &Daemon, agent: &str, told: u64) -> Option<QueueNews> {
        let update = self.queue(daemon, agent, Ok(told)).await.ok()?;
        (update.last > told).then_some(QueueNews(told, update))
    }

    pub fn queue_message(
        &self,
        news: QueueNews,
        subscription: &str,
    ) -> (u64, SessionOutboundMessage) {
        let QueueNews(before, update) = news;
        let last = update.last;
        let payload = AgentQueueUpdateMessagePayload {
            subscription_id: Some(subscription.to_owned()),
            epoch: self.count.clone(),
            prev_seq: number(before),
            seq: number(last),
            event: delta(update),
        };
        let message = AgentQueueUpdateMessage {
            r#type: Default::default(),
            payload,
        };
        (
            last,
            SessionOutboundMessage::AgentQueueUpdate(Box::new(message)),
        )
    }
}

pub async fn answer(
    daemon: &Daemon,
    request: AgentQueueSyncRequestMessage,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let lists = &daemon.lists;
    let after = match &request.sync {
        None => Err(Whole::New),
        Some(cursor) if cursor.epoch != lists.count => Err(Whole::OtherCount),
        Some(cursor) => u64::try_from(cursor.after_seq).map_err(|_| Whole::TooOld),
    };
    let agent = request.args.agent_id;
    let mut payload = AgentQueueSyncResponseMessagePayload {
        request_id: request.request_id,
        subscription_id: None,
        sync: None,
        snapshot: None,
        delta: None,
        error: None,
    };
    let wanted = request.subscribe.as_ref();
    let named = wanted.and_then(|wanted| wanted.subscription_id.as_deref());
    let update = lists.queue(daemon, &agent, after).await;
    let update = update.map_err(|error| match error {
        AgentError::NotFound(id) => format!("Unknown agent '{id}'"),
        error => error.to_string(),
    });
    // As in Paseo, an unknown agent is the first thing to complain about.
    let update = update.and_then(|update| match subscription_id::allow(outbox.form, named) {
        Ok(()) => Ok(update),
        Err(refusal) => Err(refusal.to_string()),
    });
    match update {
        Err(error) => payload.error = Some(error),
        Ok(update) => {
            let id = wanted.map(|wanted| subscription_id::new(wanted.subscription_id.as_deref()));
            if let Some(id) = &id {
                outbox.follow_queue(id.clone(), agent, update.last);
            }
            payload.subscription_id = id;
            payload.sync = Some(SyncResponseMeta {
                mode: match update.whole {
                    Some(_) => SyncResponseMetaMode::Snapshot,
                    None => SyncResponseMetaMode::Changes,
                },
                epoch: lists.count.clone(),
                head_seq: number(update.last),
                start_seq: None,
                has_older: None,
                has_newer: None,
                reason: update.whole.map(|why| match why {
                    Whole::New => SyncResponseMetaReason::NoCursor,
                    Whole::OtherCount => SyncResponseMetaReason::EpochChanged,
                    Whole::TooOld => SyncResponseMetaReason::CursorExpired,
                }),
            });
            let whole = update.whole.is_some();
            let delta = delta(update);
            if whole {
                let held = delta.meta.as_ref().is_some_and(|meta| meta.held);
                payload.snapshot = Some(AgentQueueSyncResponseMessagePayloadSnapshot {
                    items: delta.upserts,
                    meta: AgentQueueSyncResponseMessagePayloadSnapshotMeta { held },
                });
            } else {
                payload.delta = Some(delta);
            }
        }
    }
    SessionOutboundMessage::AgentQueueSyncResponse(Box::new(AgentQueueSyncResponseMessage {
        r#type: Default::default(),
        payload,
    }))
}

fn delta(update: Update<Waiting>) -> AgentQueueSyncResponseMessagePayloadDelta {
    let mut meta = None;
    let mut upserts = vec![];
    for (seq, entry) in update.entries {
        match entry {
            Waiting::Held(held) => {
                meta = Some(AgentQueueSyncResponseMessagePayloadSnapshotMeta { held });
            }
            Waiting::Message(message) => {
                upserts.push(AgentQueueSyncResponseMessagePayloadSnapshotItemsItem {
                    seq: number(seq),
                    value: queue_requests::waiting(*message),
                });
            }
        }
    }
    let removals = update.removed.into_iter().filter_map(|(seq, id)| {
        Some(VersionedRemoval {
            id: id.strip_prefix("item:")?.to_owned(),
            seq: number(seq),
        })
    });
    AgentQueueSyncResponseMessagePayloadDelta {
        upserts,
        removals: removals.collect(),
        meta,
    }
}
