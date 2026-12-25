//! What the agents of a workspace do. The daemon says it of the workspace too, but later.

use std::collections::BTreeMap;

use paseo_client::chat::Time;
use paseo_client::directory::Agent;

use crate::key::HostId;
use crate::state::State;

const PARENT: &str = "paseo.parent-agent-id";
const PARENT_HOST: &str = "paseo.parent-server-id";

/// By their id.
pub(crate) type Agents<'a> = BTreeMap<&'a str, &'a Agent>;

/// What the busiest agent of a workspace does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub state: State,
    pub since: Option<Time>,
    agent: String,
}

/// By the id of the workspace, for one daemon.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activities(BTreeMap<String, Activity>);

impl Activities {
    pub fn get(&self, workspace: &str) -> Option<&Activity> {
        self.0.get(workspace)
    }

    /// Takes over what the agents do now. `host` is their daemon.
    pub fn follow<'a>(&mut self, agents: impl Iterator<Item = &'a Agent>, host: &HostId) {
        let agents: Agents<'_> = agents.map(|agent| (&*agent.said.id, agent)).collect();
        let before = std::mem::take(&mut self.0);
        for agent in agents.values() {
            if let Some(workspace) = counts_for(agent, &agents, host) {
                self.count(workspace, agent);
            }
        }
        for (workspace, activity) in &mut self.0 {
            if let Some(before) = before.get(workspace) {
                activity.keep_time_of(before, &agents);
            }
        }
    }

    fn count(&mut self, workspace: &str, agent: &Agent) {
        let own = Activity {
            state: State::of(agent),
            since: attention(agent).or_else(|| Time::parse(&agent.said.updated_at)),
            agent: agent.said.id.clone(),
        };
        let known = self.0.get(workspace);
        if known.is_none_or(|known| own.outranks(known)) {
            self.0.insert(workspace.into(), own);
        }
    }
}

impl Activity {
    fn outranks(&self, other: &Self) -> bool {
        let urgency = self.state.urgency().cmp(&other.state.urgency());
        urgency.is_lt() || urgency.is_eq() && self.since > other.since
    }

    /// An agent that works is always new. That is no news as long as the workspace is as before.
    fn keep_time_of(&mut self, before: &Self, agents: &Agents<'_>) {
        if before.state != self.state {
            return;
        }
        let has_attention = || {
            agents
                .get(&*self.agent)
                .copied()
                .and_then(attention)
                .is_some()
        };
        if before.agent == self.agent || !has_attention() {
            self.since = before.since;
        }
    }
}

fn attention(agent: &Agent) -> Option<Time> {
    let time = agent.said.attention_timestamp.as_ref()?.as_deref()?;
    Time::parse(time)
}

/// The workspace that an agent works in, unless it is archived.
pub(crate) fn workspace_of(agent: &Agent) -> Option<&str> {
    let said = &agent.said;
    let is_archived = said.archived_at.iter().flatten().next().is_some();
    said.workspace_id
        .as_deref()
        .filter(|id| !is_archived && !id.is_empty())
}

/// The agent of the same daemon that started this one.
pub(crate) fn parent_of<'a>(agent: &'a Agent, host: &HostId) -> Option<&'a str> {
    let label = |name: &str| {
        let label = agent.said.labels.as_ref()?.get(name)?.trim();
        (!label.is_empty()).then_some(label)
    };
    label(PARENT).filter(|_| label(PARENT_HOST).is_none_or(|own| own == host.0))
}

/// The workspace that an agent counts for. One that another agent started there does not count.
pub(crate) fn counts_for<'a>(
    agent: &'a Agent,
    agents: &Agents<'_>,
    host: &HostId,
) -> Option<&'a str> {
    let workspace = workspace_of(agent).filter(|_| agent.said.background != Some(true))?;
    let is_first = parent_of(agent, host).is_none_or(|parent| {
        let parent = agents.get(parent);
        let elsewhere = parent.and_then(|parent| parent.said.workspace_id.as_deref());
        elsewhere.is_some_and(|other| !other.trim().is_empty() && other.trim() != workspace.trim())
    });
    is_first.then_some(workspace)
}
