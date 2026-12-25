//! Agents that work for other agents, and what happens to them when those are archived. Clients
//! and Paseo itself keep this in an agent's labels.

use serde_json::{Map, Value};

use super::{Agent, Plan};

const PARENT: &str = "paseo.parent-agent-id";
const PARENT_SERVER: &str = "paseo.parent-server-id";
/// A client's name follows. The client has the agent open in a tab while the value is `true`.
const OPEN_TAB: &str = "paseo.open-agent-tab.";

/// The agent that one with these labels works for.
pub fn parent_in(labels: &Map<String, Value>) -> Option<&str> {
    let parent = labels.get(PARENT)?.as_str()?.trim();
    Some(parent).filter(|parent| !parent.is_empty())
}

impl Plan {
    /// Lets the agent stand on its own, whatever its labels say.
    pub fn work_for_nobody(&mut self) {
        self.labels
            .retain(|name, _| name != PARENT && name != PARENT_SERVER);
    }

    /// Like [`Plan::work_for`], for a caller that uses the tools of this daemon.
    pub fn work_for_one_on(&mut self, server: &str, caller: &str) {
        self.labels.insert(PARENT_SERVER.into(), server.into());
        self.work_for(caller);
    }

    /// Makes the agent work for `caller`, which asks for it.
    pub fn work_for(&mut self, caller: &str) {
        self.labels.insert(PARENT.into(), caller.into());
    }
}

impl Agent {
    /// The agent that this one works for.
    pub fn parent(&self) -> Option<&str> {
        parent_in(&self.labels)
    }

    /// Makes the agent stand on its own. `false` if it did already.
    pub fn detach(&mut self) -> bool {
        let server = self.labels.get(PARENT_SERVER).and_then(Value::as_str);
        if self.parent().is_none() && server.is_none_or(str::is_empty) {
            return false;
        }
        self.labels.retain(|name, _| {
            name != PARENT && name != PARENT_SERVER && !name.starts_with(OPEN_TAB)
        });
        true
    }

    /// Whether the agent stays when `parent` is archived, because the user works with it too.
    pub fn outlives(&self, parent: &Agent) -> bool {
        let elsewhere = matches!((&self.workspace_id, &parent.workspace_id),
            (Some(own), Some(other)) if own != other);
        let mut labels = self.labels.iter();
        elsewhere || labels.any(|(name, value)| name.starts_with(OPEN_TAB) && value == "true")
    }

    /// Puts the agent away since `at`. One that is away already stays so since the first time.
    pub fn archive(&mut self, at: &str) {
        self.archived_at.get_or_insert_with(|| at.into());
        self.attention = None;
        // Only the open conversation knows it.
        self.usage = None;
        if self.updated_at.as_str() < at {
            self.updated_at = at.into();
        }
    }

    /// Brings an archived agent back.
    pub fn bring_back(&mut self, now: &str) {
        self.archived_at = None;
        self.updated_at = now.into();
    }

    /// Moves the agent to another workspace, with more labels. It only keeps working for another
    /// agent if the new labels say so.
    pub fn move_to(&mut self, workspace: Option<String>, labels: Map<String, Value>) {
        self.workspace_id = workspace.or(self.workspace_id.take());
        self.labels.shift_remove(PARENT);
        self.labels.extend(labels);
        if self.parent().is_none() {
            self.labels.shift_remove(PARENT);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::{Plan, Session};
    use super::*;

    fn agent(workspace: &str, labels: Value) -> Agent {
        let plan = Plan {
            workspace_id: Some(workspace.into()),
            labels: labels.as_object().cloned().unwrap(),
            ..Plan::default()
        };
        Agent::new(plan, Session::default(), "1")
    }

    #[test]
    fn only_a_helper_that_nobody_looks_at_goes_with_its_parent() {
        let parent = agent("w", json!({}));
        let tab = |open: &str| agent("w", json!({ PARENT: "p", "paseo.open-agent-tab.c": open }));
        assert!(!tab("false").outlives(&parent));
        assert!(tab("true").outlives(&parent));
        assert!(agent("other", json!({ PARENT: "p" })).outlives(&parent));
    }

    #[test]
    fn a_detached_agent_keeps_only_its_other_labels() {
        let labels = json!({ PARENT: " p ", "paseo.open-agent-tab.c": "true", "area": "x" });
        let mut helper = agent("w", labels);
        assert_eq!(helper.parent(), Some("p"));
        assert!(helper.detach());
        assert_eq!(helper.labels, Map::from_iter([("area".into(), "x".into())]));
        assert!(!helper.detach());
    }

    #[test]
    fn an_agent_that_moves_leaves_its_parent() {
        let mut helper = agent("w", json!({ PARENT: "p", "area": "x" }));
        helper.move_to(Some("v".into()), Map::new());
        assert_eq!(helper.workspace_id.as_deref(), Some("v"));
        assert_eq!(Value::from(helper.labels.clone()), json!({ "area": "x" }));
        helper.move_to(None, Map::from_iter([(PARENT.into(), "q".into())]));
        assert_eq!(helper.workspace_id.as_deref(), Some("v"));
        assert_eq!(helper.parent(), Some("q"));
    }

    #[test]
    fn an_archived_agent_stays_archived_since_the_first_time() {
        let mut agent = agent("w", json!({}));
        agent.archive("2");
        agent.archive("3");
        assert_eq!(agent.archived_at.as_deref(), Some("2"));
        assert_eq!(agent.updated_at, "3");
        agent.archive("1");
        assert_eq!(agent.updated_at, "3");
    }

    #[test]
    fn an_archived_agent_forgets_how_full_its_conversation_is() {
        let mut agent = agent("w", json!({}));
        agent.usage = Some(crate::agents::Usage::default());
        agent.archive("2");
        assert_eq!(agent.usage, None);
    }
}
