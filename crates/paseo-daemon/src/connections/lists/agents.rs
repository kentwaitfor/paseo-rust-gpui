//! The list of agents.

use std::collections::HashSet;

use paseo_core::agents::{Reach, Visibility};
use paseo_protocol::{
    FetchAgentsRequestMessage, FetchAgentsRequestMessageScope, FetchAgentsRequestMessageSync,
    FetchAgentsResponseMessage, FetchAgentsResponseMessagePayload,
    FetchAgentsResponseMessagePayloadPageInfo, SessionOutboundMessage,
};

use super::{Agent, Lists, number};
use crate::connections::agent_requests::ListError;
use crate::connections::outbox::{Outbox, WantedAgents};
use crate::connections::{Daemon, agent_requests, subscription_id};

impl Lists {
    /// An agent as it is now, and the number of its last change. `None` if the list does not have
    /// it any more.
    ///
    /// The list is locked while the agent is read, so that an older state never gets a newer
    /// number.
    pub async fn agent(&self, daemon: &Daemon, id: &str) -> (Option<Agent>, i64) {
        let mut agents = self.agents.lock().await;
        if let Ok(agent) = daemon.agents.get(id).await
            && agent_requests::fits(daemon, None, &agent)
            && daemon.workspaces.has(agent.workspace_id.as_deref()).await
        {
            let entry = agent_requests::entry(daemon, &agent).await;
            let seq = agents.set(id, entry.clone());
            return (Some(entry), number(seq));
        }
        (None, number(agents.remove(id)))
    }
}

pub async fn answer(
    daemon: &Daemon,
    request: FetchAgentsRequestMessage,
    outbox: &Outbox,
) -> Result<SessionOutboundMessage, ListError> {
    let wanted = request.subscribe.as_ref();
    let id = wanted.map(|wanted| subscription_id::new(wanted.subscription_id.as_deref()));
    let reach = agent_requests::reach(&request, outbox.form);
    let count = request.sync.as_ref();
    let count = count.map(|_| daemon.lists.count(reach));
    let filter = request.filter.clone();
    let (answered, held) = match request.sync.clone() {
        Some(sync) => {
            let (payload, held) = agents(daemon, request, id.clone(), reach, &sync).await?;
            (payload, Some(held))
        }
        None => {
            let page = request.page.as_ref();
            let later = page.is_some_and(|page| page.cursor.is_some());
            let payload = agent_requests::list(daemon, request, id.clone(), outbox.form).await?;
            let whole = !later && !payload.page_info.has_more;
            let entries = payload.entries.iter();
            let held = whole.then(|| entries.map(|one| one.agent.id.clone()).collect());
            (payload, held)
        }
    };
    if let Some(subscription) = id {
        outbox.follow_agents(WantedAgents {
            subscription,
            reach,
            count,
            filter,
            held,
        });
    }
    let message = FetchAgentsResponseMessage {
        r#type: Default::default(),
        payload: answered,
    };
    Ok(SessionOutboundMessage::FetchAgentsResponse(Box::new(
        message,
    )))
}

/// Returns the ids of all agents that the client has then, too.
async fn agents(
    daemon: &Daemon,
    request: FetchAgentsRequestMessage,
    subscription: Option<String>,
    reach: Reach,
    sync: &FetchAgentsRequestMessageSync,
) -> Result<(FetchAgentsResponseMessagePayload, HashSet<String>), ListError> {
    if request.scope != Some(FetchAgentsRequestMessageScope::Active) || request.filter.is_some() {
        let need = "Sequenced agent directory reads require scope=active and no filter.";
        return Err(ListError::Invalid(need));
    }
    let lists = &daemon.lists;
    let mut tracked = lists.agents.lock().await;
    let hidden = daemon.workspaces.hidden().await;
    let seen = |entry: &Agent| {
        let workspace = entry.agent.workspace_id.as_ref();
        let visibility = match entry.agent.background {
            Some(true) => Visibility::Background,
            _ => Visibility::Shown,
        };
        reach.has(visibility, workspace.is_some_and(|id| hidden.contains(id)))
    };
    let mut held = HashSet::new();
    let mut entries = vec![];
    for agent in agent_requests::active(daemon, daemon.agents.all(false).await).await {
        let entry = agent_requests::entry(daemon, &agent).await;
        if seen(&entry) {
            held.insert(agent.id.clone());
        }
        entries.push((agent.id.clone(), entry));
    }
    tracked.set_all(entries);
    let update = tracked.read(lists.after(sync, reach));
    drop(tracked);
    let meta = lists.meta(&update, reach);
    let entries = update.entries.into_iter();
    let entries = entries.filter(|(_, entry)| seen(entry));
    let entries = entries.map(|(seq, mut entry)| {
        entry.sync_seq = Some(number(seq));
        entry
    });
    let payload = FetchAgentsResponseMessagePayload {
        request_id: request.request_id,
        subscription_id: subscription.map(Some),
        entries: entries.collect(),
        page_info: FetchAgentsResponseMessagePayloadPageInfo {
            next_cursor: None,
            prev_cursor: None,
            has_more: false,
            total_count: None,
        },
        sync: Some(meta),
    };
    Ok((payload, held))
}
