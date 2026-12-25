//! The tabs that the user closed, so that they can come back.
//!
//! Only those of agents can. A terminal has ended, and what was in a draft is gone.

use std::collections::BTreeMap;
use std::sync::Arc;

use paseo_client::directory::Agent;

use crate::key::WorkspaceKey;
use crate::tabs::Subject;

/// The tab of an agent as it was when it closed.
#[derive(Debug, Clone, PartialEq)]
pub struct ClosedTab {
    pub agent: String,
    /// The agent was archived with it.
    pub is_archived: bool,
    /// The agent before that, if it was known.
    pub was: Option<Arc<Agent>>,
    pub(crate) place: Place,
}

/// Where a tab was in the row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub at: usize,
    /// The one to its left.
    pub after: Option<Subject>,
}

/// Of each workspace the last ones. The newest comes last.
#[derive(Debug, Default)]
pub struct ClosedTabs(BTreeMap<WorkspaceKey, Vec<ClosedTab>>);

impl ClosedTabs {
    const MOST: usize = 10;

    /// Adds tabs that closed together, from left to right.
    pub fn push(&mut self, workspace: &WorkspaceKey, tabs: impl IntoIterator<Item = ClosedTab>) {
        for tab in tabs {
            self.forget(workspace, &tab.agent);
            let own = self.0.entry(workspace.clone()).or_default();
            own.push(tab);
            if own.len() > Self::MOST {
                own.remove(0);
            }
        }
    }

    /// Takes the one that closed last.
    pub fn pop(&mut self, workspace: &WorkspaceKey) -> Option<ClosedTab> {
        self.0.get_mut(workspace)?.pop()
    }

    pub fn forget(&mut self, workspace: &WorkspaceKey, agent: &str) {
        if let Some(own) = self.0.get_mut(workspace) {
            own.retain(|tab| tab.agent != agent);
        }
    }

    pub fn has_any(&self, workspace: &WorkspaceKey) -> bool {
        self.0.get(workspace).is_some_and(|own| !own.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key::HostId;

    fn tab(agent: &str) -> ClosedTab {
        ClosedTab {
            agent: agent.into(),
            is_archived: true,
            was: None,
            place: Place { at: 0, after: None },
        }
    }

    #[test]
    fn the_last_ones_come_back_one_by_one() {
        let key = |id: &str| WorkspaceKey {
            host: HostId("host".into()),
            id: id.into(),
        };
        let (here, there) = (key("here"), key("there"));
        let mut closed = ClosedTabs::default();
        let all: Vec<_> = (0..12).map(|at| at.to_string()).collect();
        closed.push(&here, all.iter().map(|id| tab(id)));
        closed.push(&here, [tab("5")]);
        closed.forget(&here, "11");
        assert!(closed.has_any(&here) && !closed.has_any(&there));
        assert_eq!(closed.pop(&there), None);
        let mut back = String::new();
        while let Some(tab) = closed.pop(&here) {
            back += &format!("{} ", tab.agent);
        }
        assert_eq!(back, "5 10 9 8 7 6 4 3 2 ");
        assert!(!closed.has_any(&here));
    }
}
