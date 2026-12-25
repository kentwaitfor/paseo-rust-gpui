//! The conversations that a client follows.

use std::collections::BTreeSet;

use paseo_core::agents::Status;
use paseo_protocol::{
    SessionOutboundMessage, SetAgentTimelineSubscriptionRequestMessage,
    SetAgentTimelineSubscriptionResponseMessage,
    SetAgentTimelineSubscriptionResponseMessagePayload, TimelineFreshness,
};
use uuid::Uuid;

use super::number;
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, describe_agent};

/// Follows conversations. A client that says how far it got also hears where it is up to date.
pub async fn answer(
    daemon: &Daemon,
    request: SetAgentTimelineSubscriptionRequestMessage,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let ids: BTreeSet<String> = request.agent_ids.into_iter().collect();
    let subscription = Uuid::new_v4().to_string();
    // This comes first. A row that is added during the comparison then reaches the client too.
    outbox.follow_timelines(subscription.clone(), ids.iter().cloned().collect());
    let mut payload = SetAgentTimelineSubscriptionResponseMessagePayload {
        subscription_id: Some(subscription),
        agent_ids: ids.iter().cloned().collect(),
        request_id: request.request_id,
        timelines: None,
        agents: None,
    };
    if let Some(cursors) = request.cursors {
        let timelines = payload.timelines.get_or_insert_default();
        let agents = payload.agents.get_or_insert_default();
        for id in ids {
            let Some(cursor) = cursors.get(&id) else {
                continue;
            };
            let current = daemon.agents.look(&id, |agent, history| {
                let last = number(history.next_seq() - 1);
                let current =
                    (&cursor.epoch, cursor.seq) == (&history.epoch_for(outbox.form.rewinds), last);
                // As in Paseo, a closed agent is not compared, so the client reads it again.
                let open = agent.status() != Status::Closed;
                Ok((open && current).then(|| describe_agent::agent(agent)))
            });
            let freshness = match current.await {
                Ok(Some(agent)) => {
                    agents.insert(id.clone(), agent);
                    TimelineFreshness::Current
                }
                _ => TimelineFreshness::Behind,
            };
            timelines.insert(id, freshness);
        }
    }
    let answer = SetAgentTimelineSubscriptionResponseMessage {
        r#type: Default::default(),
        payload,
    };
    SessionOutboundMessage::AgentTimelineSetSubscriptionResponse(Box::new(answer))
}
