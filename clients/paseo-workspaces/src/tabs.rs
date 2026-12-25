//! The tabs of an open workspace, one for each of its agents.
//!
//! The original also has tabs for terminals, files and more, and can put several beside each other.

use std::collections::BTreeSet;

use paseo_client::chat::Time;
use paseo_client::directory::Agent;

use crate::activity::{Agents, counts_for, workspace_of};
use crate::key::WorkspaceKey;
use crate::state::State;

/// Which agents have a tab, from left to right, and which of them is to see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tabs {
    workspace: WorkspaceKey,
    /// The IDs of the agents.
    open: Vec<String>,
    selected: Option<String>,
    /// The user asked for these, so they stay until the daemon knows better.
    asked: BTreeSet<String>,
}

/// What a tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub agent: String,
    /// `None` until the agent has a name of its own.
    pub title: Option<String>,
    pub provider: Option<String>,
    pub state: Option<State>,
    pub is_selected: bool,
    pub last_activity: Option<Time>,
}

impl Tabs {
    pub fn new(workspace: WorkspaceKey) -> Self {
        Self {
            workspace,
            open: Vec::new(),
            selected: None,
            asked: BTreeSet::new(),
        }
    }

    pub fn workspace(&self) -> &WorkspaceKey {
        &self.workspace
    }

    /// The agent whose chat is to see.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// The agents that have a tab.
    pub fn open(&self) -> &[String] {
        &self.open
    }

    pub fn select(&mut self, agent: &str) {
        if self.has(agent) {
            self.selected = Some(agent.into());
        }
    }

    /// Goes to the agent. It gets a tab if it has none, whatever is known of it.
    pub fn go_to(&mut self, agent: &str) {
        self.asked.insert(agent.into());
        self.add(agent);
        self.select(agent);
    }

    /// Takes over which agents there are. `is_complete` tells that a missing one is gone. An agent
    /// that another one started in the same workspace gets no tab by itself, but keeps the one it
    /// has.
    pub fn follow<'a>(&mut self, agents: impl Iterator<Item = &'a Agent>, is_complete: bool) {
        let agents: Agents<'_> = agents.map(|agent| (&*agent.said.id, agent)).collect();
        let workspace = self.workspace.id.clone();
        let is_here = |id: &str| {
            let agent = agents.get(id).copied();
            agent.and_then(workspace_of) == Some(&*workspace)
        };
        if is_complete {
            // From now on, these go when they are archived, as all others do.
            self.asked.retain(|id| {
                let place = agents.get(&**id).and_then(|agent| workspace_id(agent));
                place.is_none() || place == Some(&*workspace) && !is_here(id)
            });
            for id in self.open.clone() {
                if !is_here(&id) && !self.asked.contains(&id) {
                    self.remove(&id);
                }
            }
        }
        let mut news: Vec<_> = agents
            .values()
            .filter(|agent| {
                counts_for(agent, &agents, &self.workspace.host) == Some(&*self.workspace.id)
            })
            .collect();
        news.sort_by_key(|agent| (Time::parse(&agent.said.created_at), &agent.said.id));
        for agent in news {
            self.add(&agent.said.id);
        }
    }

    /// From left to right.
    pub fn shown<'a>(&self, agent: impl Fn(&str) -> Option<&'a Agent>) -> Vec<Tab> {
        let tab = |id: &String| {
            let agent = agent(id);
            let said = agent.map(|agent| &agent.said);
            Tab {
                agent: id.clone(),
                title: said.and_then(|said| own_title(said.title.as_deref()?)),
                provider: said.map(|said| said.provider.to_string()),
                state: agent.map(State::of),
                is_selected: self.selected.as_ref() == Some(id),
                last_activity: said.and_then(|said| Time::parse(&said.updated_at)),
            }
        };
        self.open.iter().map(tab).collect()
    }

    fn has(&self, agent: &str) -> bool {
        self.open.iter().any(|open| open == agent)
    }

    /// The first tab is to see until the user selects another one.
    fn add(&mut self, agent: &str) {
        if !self.has(agent) {
            self.open.push(agent.into());
            self.selected.get_or_insert_with(|| agent.into());
        }
    }

    /// The tab to the right takes its place, or the one to the left if it was the last.
    fn remove(&mut self, agent: &str) {
        let Some(at) = self.open.iter().position(|open| open == agent) else {
            return;
        };
        self.open.remove(at);
        if self.selected.as_deref() == Some(agent) {
            let next = self.open.get(at).or(self.open.last());
            self.selected = next.cloned();
        }
    }
}

fn workspace_id(agent: &Agent) -> Option<&str> {
    agent
        .said
        .workspace_id
        .as_deref()
        .filter(|id| !id.is_empty())
}

/// The original starts agents with a name that says nothing.
fn own_title(title: &str) -> Option<String> {
    let title = title.trim();
    let says_nothing = title.is_empty() || title.to_lowercase() == "new agent";
    (!says_nothing).then(|| title.into())
}

const LEAST: f32 = 64.;
const MOST: f32 = 160.;
/// The icon, what is between it and the title, and the space at both ends.
const AROUND_TITLE: f32 = 14. + 4. + 2. * 8.;
const GAP: f32 = 4.;
const ROW_PADDING: f32 = 4.;

/// Shares the row among its tabs, of which each is as wide as its title needs. If there is not
/// enough room they all get narrower, and in the end the row scrolls. All sizes are in points.
pub fn tab_widths(room: f32, titles: &[f32]) -> Vec<f32> {
    let count = titles.len() as f32;
    let room = (room - ROW_PADDING * 2. - (count - 1.).max(0.) * GAP).max(0.);
    let wanted = titles
        .iter()
        .map(|title| (AROUND_TITLE + title).clamp(LEAST, MOST));
    let (total, least) = (wanted.clone().sum::<f32>(), LEAST * count);
    let scrolls = room < least;
    let less = if !scrolls && total > room {
        (total - room) / (total - least)
    } else {
        0.
    };
    let width = |wanted: f32| (wanted - (wanted - LEAST) * less).round();
    wanted.map(width).collect()
}

#[cfg(test)]
mod tests {
    use paseo_client::directory::{Placement, Turn};
    use serde_json::{Value, json};

    use super::*;
    use crate::key::HostId;

    fn agent(id: &str, workspace: &str, minute: u32, more: &Value) -> Agent {
        let time = format!("2026-01-01T00:{minute:02}:00.000Z");
        let mut said = json!({
            "id": id, "provider": "mock", "cwd": "/", "workspaceId": workspace, "model": null,
            "createdAt": time, "updatedAt": time, "lastUserMessageAt": null, "status": "idle",
            "capabilities": {
                "supportsStreaming": true, "supportsSessionPersistence": true,
                "supportsDynamicModes": true, "supportsMcpServers": true,
                "supportsReasoningStream": true, "supportsToolInvocations": true,
            },
            "currentModeId": null, "availableModes": [], "pendingPermissions": [],
            "persistence": null, "title": null, "labels": {},
        });
        let more = more.as_object().unwrap().clone();
        said.as_object_mut().unwrap().extend(more);
        Agent {
            said: serde_json::from_value(said).unwrap(),
            placement: Placement::Unsaid,
            turn: Turn::default(),
            stopping: None,
        }
    }

    fn tabs() -> Tabs {
        Tabs::new(WorkspaceKey {
            host: HostId("host".into()),
            id: "here".into(),
        })
    }

    #[test]
    fn every_agent_of_the_workspace_gets_a_tab() {
        let mut tabs = tabs();
        let none = json!({});
        let mut agents = vec![
            agent("late", "here", 3, &none),
            agent("early", "here", 1, &none),
            agent("elsewhere", "there", 1, &none),
            agent(
                "archived",
                "here",
                1,
                &json!({ "archivedAt": "2026-01-01T00:02:00.000Z" }),
            ),
            agent("hidden", "here", 1, &json!({ "background": true })),
            agent(
                "helper",
                "here",
                2,
                &json!({ "labels": { "paseo.parent-agent-id": "early" } }),
            ),
        ];
        tabs.follow(agents.iter(), false);
        assert_eq!(tabs.open(), ["early", "late"]);
        assert_eq!(tabs.selected(), Some("early"));
        // A new one comes last, however old it is.
        agents.push(agent("older", "here", 0, &none));
        tabs.follow(agents.iter(), true);
        assert_eq!(tabs.open(), ["early", "late", "older"]);
        tabs.select("helper");
        assert_eq!(tabs.selected(), Some("early"));
        // The user can still open what gets none by itself.
        tabs.go_to("helper");
        tabs.follow(agents.iter(), true);
        assert_eq!(tabs.open(), ["early", "late", "older", "helper"]);
        assert_eq!(tabs.selected(), Some("helper"));
    }

    #[test]
    fn the_tab_of_a_gone_agent_closes() {
        let mut tabs = tabs();
        let none = json!({});
        let all = ["a", "b", "c"].map(|id| agent(id, "here", 1, &none));
        tabs.follow(all.iter(), true);
        tabs.select("b");
        let left = |ids: &[&str]| -> Vec<Agent> {
            let is_left = |agent: &&Agent| ids.contains(&&*agent.said.id);
            all.iter().filter(is_left).cloned().collect()
        };
        // It may only be missing because the rest has not come yet.
        tabs.follow(left(&["a"]).iter(), false);
        assert_eq!(tabs.open(), ["a", "b", "c"]);
        tabs.follow(left(&["a", "c"]).iter(), true);
        assert_eq!(tabs.selected(), Some("c"));
        tabs.follow(left(&["a"]).iter(), true);
        assert_eq!(tabs.selected(), Some("a"));
        tabs.follow(left(&[]).iter(), true);
        assert_eq!((tabs.open().len(), tabs.selected()), (0, None));
    }

    #[test]
    fn a_link_opens_an_agent_that_is_not_known_yet() {
        let mut tabs = tabs();
        tabs.go_to("asked");
        tabs.follow([].iter(), true);
        assert_eq!(tabs.open(), ["asked"]);
        assert_eq!(tabs.shown(|_| None)[0].title, None);
        let none = json!({});
        tabs.follow([agent("asked", "here", 1, &none)].iter(), true);
        tabs.follow([].iter(), true);
        assert_eq!(tabs.open(), [""; 0]);
    }

    #[test]
    fn a_tab_shows_a_title_that_says_something() {
        let mut tabs = tabs();
        for (title, shown) in [
            (json!(" Fix it "), Some("Fix it")),
            (json!("New Agent"), None),
            (json!(" "), None),
            (json!(null), None),
        ] {
            let agent = agent("a", "here", 1, &json!({ "title": title }));
            tabs.follow([&agent].into_iter(), true);
            let tab = &tabs.shown(|_| Some(&agent))[0];
            assert_eq!(tab.title.as_deref(), shown);
            assert_eq!(tab.state, Some(State::Done));
            assert!(tab.is_selected);
        }
    }

    #[test]
    fn tabs_share_the_room() {
        assert_eq!(tab_widths(500., &[]), [0.; 0]);
        assert_eq!(tab_widths(500., &[10., 60., 400.]), [64., 94., 160.]);
        // Each gives up the same part of what it has beyond the least.
        assert_eq!(tab_widths(272., &[10., 60., 400.]), [64., 79., 113.]);
        // Below that, they scroll at their full width.
        assert_eq!(tab_widths(200., &[10., 60., 400.]), [64., 94., 160.]);
    }
}
