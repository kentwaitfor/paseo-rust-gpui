//! The second try after not all finished subagents could be archived.

use std::collections::BTreeSet;

use crate::subagents::{Child, Row};

/// The subagents of one parent that stayed. As in Paseo, it is over as soon as others are finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retry {
    stayed: BTreeSet<Child>,
    /// Those that were finished when it was last looked at. They may have yet to come back.
    finished: BTreeSet<Child>,
}

impl Retry {
    /// `None` if there is nothing to try again.
    pub fn new(stayed: BTreeSet<Child>, rows: &[Row]) -> Option<Self> {
        (!stayed.is_empty()).then(|| Self {
            stayed,
            finished: finished(rows),
        })
    }

    /// Whether it still goes for what is in the list now.
    pub fn follow(&mut self, rows: &[Row]) -> bool {
        let now = finished(rows);
        if now == self.finished {
            return true;
        }
        self.finished = now;
        self.finished == self.stayed
    }

    pub fn count(&self) -> usize {
        self.stayed.len()
    }
}

fn finished(rows: &[Row]) -> BTreeSet<Child> {
    let finished = rows.iter().filter(|row| row.is_finished);
    finished.map(|row| row.child.clone()).collect()
}

#[cfg(test)]
mod tests {
    use paseo_client::subagents::Shown;
    use serde_json::json;

    use super::*;
    use crate::subagents::{Parent, rows};
    use crate::{AgentId, AgentKey, HostId, testing};

    fn list(agents: &[(&str, &str)]) -> Vec<Row> {
        let agents: Vec<_> = agents
            .iter()
            .map(|(id, status)| {
                let labels = json!({ "paseo.parent-agent-id": "parent" });
                let more = json!({ "labels": labels, "status": status });
                testing::agent(id, "here", 1, &more)
            })
            .collect();
        let parent = Parent::Agent("parent".into());
        let host = HostId("host".into());
        let agents = agents.iter().map(|agent| (&host, agent));
        rows(&parent, &host, agents, &Shown::default())
    }

    fn stayed(ids: &[&str]) -> BTreeSet<Child> {
        ids.iter()
            .map(|id| Child::Agent(AgentKey::new(HostId("host".into()), AgentId::new(*id))))
            .collect()
    }

    #[test]
    fn it_waits_until_what_stayed_is_back() {
        let mut retry = Retry::new(stayed(&["a"]), &list(&[])).unwrap();
        assert!(retry.follow(&list(&[])));
        assert!(retry.follow(&list(&[("a", "idle")])));
        assert!(retry.follow(&list(&[("a", "error"), ("b", "running")])));
        assert_eq!(retry.count(), 1);
        assert_eq!(Retry::new(stayed(&[]), &list(&[])), None);
    }

    #[test]
    fn it_is_over_when_others_are_finished() {
        for agents in [&[("a", "idle"), ("b", "idle")][..], &[("a", "running")]] {
            let mut retry = Retry::new(stayed(&["a"]), &list(&[("a", "idle")])).unwrap();
            assert!(!retry.follow(&list(agents)), "{agents:?}");
        }
    }
}
