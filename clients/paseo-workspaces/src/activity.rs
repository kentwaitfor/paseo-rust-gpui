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
    let id = agent.said.workspace_id.as_deref();
    id.filter(|id| !is_archived(agent) && !id.is_empty())
}

/// The agent of the same daemon that started this one.
pub(crate) fn parent_of<'a>(agent: &'a Agent, host: &'a HostId) -> Option<&'a str> {
    let (own, parent) = parent_anywhere(agent, host)?;
    (own == host.0).then_some(parent)
}

/// The agent that started this one, after the daemon that has it.
pub(crate) fn parent_anywhere<'a>(
    agent: &'a Agent,
    host: &'a HostId,
) -> Option<(&'a str, &'a str)> {
    let label = |name: &str| {
        let label = agent.said.labels.as_ref()?.get(name)?.trim();
        (!label.is_empty()).then_some(label)
    };
    Some((label(PARENT_HOST).unwrap_or(&host.0), label(PARENT)?))
}

/// The workspace that an agent counts for. One that another agent started there does not count.
pub(crate) fn counts_for<'a>(
    agent: &'a Agent,
    agents: &Agents<'_>,
    host: &HostId,
) -> Option<&'a str> {
    let workspace = workspace_of(agent).filter(|_| agent.said.background != Some(true))?;
    let is_first = !is_started_here(agent, host, |parent| agents.get(parent).copied());
    is_first.then_some(workspace)
}

/// Whether another agent of the same workspace started it, as far as is known. Such an agent gets no
/// tab by itself, and a narrow window shows it in a sheet.
pub fn is_started_here<'a>(
    agent: &Agent,
    host: &HostId,
    get: impl Fn(&str) -> Option<&'a Agent>,
) -> bool {
    parent_of(agent, host).is_some_and(|parent| !work_apart(agent, get(parent)))
}

/// Whether they are known to be in different workspaces.
fn work_apart(agent: &Agent, parent: Option<&Agent>) -> bool {
    let workspace = |agent: &'_ Agent| {
        let id = agent.said.workspace_id.as_deref().unwrap_or_default();
        id.trim().to_owned()
    };
    let (own, other) = (workspace(agent), parent.map(workspace).unwrap_or_default());
    !own.is_empty() && !other.is_empty() && own != other
}

fn is_archived(agent: &Agent) -> bool {
    agent.said.archived_at.iter().flatten().next().is_some()
}

/// Whether an agent is archived when its tab closes. Of one that another agent started only the tab
/// goes, as long as it can still be found with that one.
pub fn archives_with_tab<'a>(
    agent: &Agent,
    host: &HostId,
    get: impl Fn(&str) -> Option<&'a Agent>,
) -> bool {
    let Some(parent) = parent_of(agent, host).filter(|_| !is_archived(agent)) else {
        return !is_archived(agent);
    };
    let parent = get(parent);
    parent.is_none_or(is_archived) || work_apart(agent, parent)
}

#[cfg(test)]
mod tests {
    use paseo_client::directory::{Placement, Turn};
    use serde_json::json;

    use super::*;

    fn agent(workspace: &str, parent: Option<&str>, is_archived: bool) -> Agent {
        let time = "2026-01-01T00:00:00.000Z";
        let labels = parent.map(|parent| json!({ PARENT: parent }));
        let said = json!({
            "id": "a", "provider": "mock", "cwd": "/", "workspaceId": workspace, "model": null,
            "createdAt": time, "updatedAt": time, "lastUserMessageAt": null, "status": "idle",
            "capabilities": {
                "supportsStreaming": true, "supportsSessionPersistence": true,
                "supportsDynamicModes": true, "supportsMcpServers": true,
                "supportsReasoningStream": true, "supportsToolInvocations": true,
            },
            "currentModeId": null, "availableModes": [], "pendingPermissions": [],
            "persistence": null, "title": null, "labels": labels.unwrap_or(json!({})),
            "archivedAt": is_archived.then_some(time),
        });
        Agent {
            said: serde_json::from_value(said).unwrap(),
            placement: Placement::Unsaid,
            turn: Turn::default(),
            stopping: None,
        }
    }

    #[test]
    fn an_agent_goes_with_its_tab_unless_it_can_be_found_elsewhere() {
        let host = HostId("host".into());
        let goes = |agent: &Agent, parent: Option<&Agent>| {
            archives_with_tab(agent, &host, |id| parent.filter(|_| id == "p"))
        };
        assert!(goes(&agent("here", None, false), None));
        assert!(!goes(&agent("here", None, true), None), "it is already");
        let (here, there) = (agent("here", None, false), agent("there", None, false));
        let helper = agent("here", Some("p"), false);
        assert!(!goes(&helper, Some(&here)));
        assert!(goes(&helper, Some(&there)));
        assert!(goes(&helper, None));
        assert!(goes(&helper, Some(&agent("here", None, true))));
        assert!(!goes(&agent("", Some("p"), false), Some(&here)));
    }
}
