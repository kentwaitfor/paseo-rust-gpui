//! News about agents, for clients that follow a list of them.

use std::collections::HashSet;

use paseo_core::agents::{Agent, Reach};
use paseo_protocol::{
    AgentUpdateMessage, AgentUpdateMessagePayload, AgentUpdateMessagePayloadRemove,
    AgentUpdateMessagePayloadUpsert, DaemonFrame, FetchAgentsRequestMessageFilter,
    FetchAgentsResponseMessagePayloadEntriesItem as AgentEntry, SessionOutboundMessage,
};

use super::Outbox;
use crate::connections::server_info::session;
use crate::connections::{Daemon, agent_requests};

pub struct WantedAgents {
    pub subscription: String,
    pub reach: Reach,
    /// The name of the count, if the client keeps a numbered copy.
    pub count: Option<String>,
    pub filter: Option<FetchAgentsRequestMessageFilter>,
    /// The agents that the client has, so that it only hears of the end of those. `None` if it
    /// got only a part of the list.
    pub held: Option<HashSet<String>>,
}

impl WantedAgents {
    /// `None` if the client does not have the agent, so that its end is no news.
    pub(super) fn remove(&mut self, agent: &str, seq: Option<i64>) -> Option<DaemonFrame> {
        if self.held.as_mut().is_some_and(|held| !held.remove(agent)) {
            return None;
        }
        let remove = AgentUpdateMessagePayloadRemove {
            subscription_id: Some(self.subscription.clone()),
            kind: Default::default(),
            agent_id: agent.into(),
            generation: self.count.clone(),
            seq: seq.filter(|_| self.count.is_some()),
        };
        let payload = AgentUpdateMessagePayload::Remove(Box::new(remove));
        Some(agent_update(payload))
    }

    pub(super) fn upsert(&mut self, entry: AgentEntry, seq: Option<i64>) -> DaemonFrame {
        if let Some(held) = &mut self.held {
            held.insert(entry.agent.id.clone());
        }
        let upsert = AgentUpdateMessagePayloadUpsert {
            subscription_id: Some(self.subscription.clone()),
            kind: Default::default(),
            agent: entry.agent,
            project: Some(entry.project),
            generation: self.count.clone(),
            seq,
        };
        agent_update(AgentUpdateMessagePayload::Upsert(Box::new(upsert)))
    }
}

fn agent_update(payload: AgentUpdateMessagePayload) -> DaemonFrame {
    let message = AgentUpdateMessage {
        r#type: Default::default(),
        payload,
    };
    session(SessionOutboundMessage::AgentUpdate(Box::new(message)))
}

impl Outbox {
    pub fn follow_agents(&self, wanted: WantedAgents) {
        let mut all = self.wanted();
        self.make_room(&mut all.agents);
        all.agents.push(wanted);
    }

    pub(super) async fn agent(
        &self,
        agent: &Agent,
        is_saved: bool,
        daemon: &Daemon,
    ) -> Vec<DaemonFrame> {
        let (counted, plain) = {
            let wanted = self.wanted();
            let mut agents = wanted.agents.iter();
            let counted = agents.clone().any(|one| one.count.is_some());
            (counted, agents.any(|one| one.count.is_none()))
        };
        if !counted && !plain {
            return vec![];
        }
        let place = agent.workspace_id.as_deref();
        let hidden = match &agent.workspace_id {
            Some(id) => daemon.workspaces.hidden().await.contains(id),
            None => false,
        };
        let placed = daemon.workspaces.has(place).await;
        let mut entry = agent_requests::entry(daemon, agent).await;
        let workspace = match place {
            Some(id) => daemon.workspaces.find(id).await,
            None => None,
        };
        let workspace = workspace.as_ref();
        // The numbered list has the agent as it is now, which can be newer than this update.
        let (mut numbered, seq) = match counted {
            true => daemon.lists.agent(daemon, &agent.id).await,
            false => (None, 0),
        };
        if !is_saved {
            // As in Paseo, news says that no turn runs, and a saved agent leaves that out.
            for entry in numbered.iter_mut().chain([&mut entry]) {
                entry.agent.active_turn.get_or_insert(None);
            }
        }
        let mut messages = vec![];
        for one in &mut self.wanted().agents {
            let seen = one.reach.has(agent.visibility, hidden);
            messages.extend(if one.count.is_some() {
                match numbered.clone().filter(|_| seen) {
                    Some(entry) => Some(one.upsert(entry, Some(seq))),
                    None => one.remove(&agent.id, Some(seq)),
                }
            } else {
                let filter = one.filter.as_ref();
                let fits = agent_requests::fits(daemon, filter, agent)
                    && agent_requests::closeness(filter, agent, workspace).is_some();
                if seen && placed && fits {
                    Some(one.upsert(entry.clone(), None))
                } else {
                    one.remove(&agent.id, None)
                }
            });
        }
        messages
    }

    pub(super) async fn removed(&self, agent: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        let (_, seq) = daemon.lists.agent(daemon, agent).await;
        let mut wanted = self.wanted();
        let agents = wanted.agents.iter_mut();
        agents
            .filter_map(|one| one.remove(agent, Some(seq)))
            .collect()
    }

    /// Whether the client follows a list with this agent in it.
    pub(super) async fn lists(&self, agent: &Agent, daemon: &Daemon) -> bool {
        let place = agent.workspace_id.as_deref();
        let Some(workspace) = place else {
            return false;
        };
        let hidden = daemon.workspaces.hidden().await.contains(workspace);
        let placed = daemon.workspaces.has(place).await;
        let workspace = daemon.workspaces.find(workspace).await;
        placed
            && self.wanted().agents.iter().any(|one| {
                let filter = one.filter.as_ref();
                one.reach.has(agent.visibility, hidden)
                    && agent_requests::fits(daemon, filter, agent)
                    && agent_requests::closeness(filter, agent, workspace.as_ref()).is_some()
            })
    }
}
