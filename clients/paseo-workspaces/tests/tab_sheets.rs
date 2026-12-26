//! Compares what is in tabs and in the sheets over them in a narrow window with what the original
//! app did. `compare/record-tab-sheets.mjs` recorded it.

use std::collections::BTreeMap;

use paseo_client::directory::{Agent, Placement, Turn};
use paseo_client::subagents::SubagentKey;
use paseo_workspaces::{
    FileSpot, HostId, PaneId, Side, Subject, Tabs, WorkspaceKey, is_started_here,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Story {
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    done: Done,
    seen: Seen,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Done {
    /// The user goes to it, from what was to see or from another tab.
    Reveal {
        target: Target,
        parent: Option<Target>,
    },
    Background {
        target: Target,
    },
    Select {
        target: Target,
    },
    Close {
        target: Target,
    },
    CloseSheet {
        target: Target,
    },
    Front {
        target: Target,
    },
    /// Out of a list that shows the sheet itself.
    Promote {
        target: Target,
        parent: Option<Target>,
        is_sheet: bool,
    },
    Hold {
        target: Target,
        is_unsaved: bool,
    },
    Widen,
    Split {
        target: Target,
        pane: usize,
    },
    /// The daemon tells of all agents. One can be archived, or no longer belong to another one.
    Follow {
        is_gone: bool,
        is_alone: bool,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum Target {
    Agent {
        agent_id: String,
    },
    Terminal {
        terminal_id: String,
    },
    File {
        path: String,
    },
    ProviderSubagent {
        parent_agent_id: String,
        subagent_id: String,
    },
    NewTab,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Seen {
    panes: Vec<SeenPane>,
    focused: usize,
    parents: BTreeMap<String, String>,
    /// The last one is on top.
    sheets: Vec<SeenSheet>,
    is_covered: bool,
}

#[derive(Debug, PartialEq, Deserialize)]
struct SeenPane {
    tabs: Vec<String>,
    selected: String,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeenSheet {
    tab: String,
    may_be_tab: bool,
    parent: Option<String>,
}

fn name(subject: &Subject) -> String {
    match subject {
        Subject::Agent(id) => format!("agent_{id}"),
        Subject::Terminal(id) => format!("terminal_{id}"),
        Subject::File(path) => format!("file_{path}"),
        Subject::View(view) => view.kind().into(),
        Subject::Subagent(key) => format!("provider_subagent_{}", key.id),
        Subject::New(_) => "new_tab_".into(),
        other => unreachable!("no story has {other:?}"),
    }
}

fn seen(tabs: &Tabs) -> Seen {
    let paned = tabs.paned();
    let panes = paned.panes().open();
    let focused = panes
        .iter()
        .position(|pane| *pane == paned.panes().focused());
    let pane = |pane: &&PaneId| SeenPane {
        tabs: paned.row(pane).iter().map(name).collect(),
        selected: name(paned.selected_in(pane).unwrap()),
    };
    let parents = paned
        .all()
        .filter_map(|own| Some((name(own), name(paned.parent_of(own)?))));
    let in_sheet = |own: &Subject| tabs.sheets().iter().any(|sheet| sheet.subject() == own);
    let sheets = tabs.sheets().iter().map(|sheet| SeenSheet {
        tab: name(sheet.subject()),
        may_be_tab: sheet.may_be_tab(),
        parent: (sheet.parent().filter(|own| tabs.has(own) || in_sheet(own))).map(name),
    });
    Seen {
        panes: panes.iter().map(pane).collect(),
        focused: focused.unwrap(),
        parents: parents.collect(),
        sheets: sheets.collect(),
        is_covered: !tabs.sheets().is_empty(),
    }
}

fn host() -> HostId {
    HostId("host".into())
}

fn tabs() -> Tabs {
    Tabs::new(WorkspaceKey {
        host: host(),
        id: "here".into(),
    })
}

fn agent(id: &str, workspace: &str, parent: Option<&str>, is_archived: bool) -> Agent {
    let time = "2026-01-01T00:00:00.000Z";
    let labels = parent.map(|parent| json!({ "paseo.parent-agent-id": parent }));
    let said = json!({
        "id": id, "provider": "mock", "cwd": "/", "workspaceId": workspace, "model": null,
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

struct Own {
    tabs: Tabs,
    agents: BTreeMap<String, Agent>,
}

impl Own {
    fn new() -> Self {
        let mut own = Self {
            tabs: tabs(),
            agents: BTreeMap::new(),
        };
        for (id, workspace, parent) in [
            ("root", "here", None),
            ("other", "here", None),
            ("child", "here", Some("root")),
            ("second", "here", Some("child")),
            ("far", "there", Some("root")),
        ] {
            own.agents
                .insert(id.into(), agent(id, workspace, parent, false));
        }
        own.tabs.go_to(Subject::Terminal("x".into()));
        own
    }

    fn is_started_here(&self, subject: &Subject) -> bool {
        let get = |id: &str| self.agents.get(id);
        match subject {
            Subject::Agent(id) => get(id).is_some_and(|agent| is_started_here(agent, &host(), get)),
            _ => false,
        }
    }

    fn subject(&self, target: Target) -> Subject {
        match target {
            Target::Agent { agent_id } => Subject::Agent(agent_id),
            Target::Terminal { terminal_id } => Subject::Terminal(terminal_id),
            Target::File { path } => Subject::File(path),
            Target::ProviderSubagent {
                parent_agent_id,
                subagent_id,
            } => Subject::Subagent(SubagentKey {
                agent: parent_agent_id,
                id: subagent_id,
            }),
            Target::NewTab => {
                let is_new = |own: &&Subject| matches!(own, Subject::New(_));
                self.tabs.paned().all().find(is_new).unwrap().clone()
            }
        }
    }

    fn run(&mut self, done: Done) {
        match done {
            Done::Reveal { target, parent } => {
                let parent = parent.map(|parent| self.subject(parent));
                let subject = self.subject(target);
                let is_started_here = self.is_started_here(&subject);
                self.tabs
                    .go_to_in_narrow(subject, parent.as_ref(), is_started_here);
            }
            Done::Background { target } => self.tabs.open_behind(self.subject(target)),
            Done::Select { target } => self.tabs.select(&self.subject(target)),
            Done::Close { target } => self.tabs.close(&[self.subject(target)]),
            Done::CloseSheet { target } => self.tabs.close_sheet(&self.subject(target)),
            Done::Front { target } => {
                let subject = self.subject(target);
                let mut sheets = self.tabs.sheets().iter();
                let sheet = sheets.find(|sheet| *sheet.subject() == subject);
                let sheet = sheet.unwrap().clone();
                self.tabs.take_out(&sheet);
            }
            Done::Promote {
                target,
                parent,
                is_sheet,
            } => {
                let parent = parent.map(|parent| self.subject(parent));
                let subject = self.subject(target);
                let is_started_here = self.is_started_here(&subject);
                let sheet = self
                    .tabs
                    .sheet_of(&subject, parent.as_ref(), is_started_here);
                assert_eq!(sheet.is_some(), is_sheet);
                if let Some(sheet) = sheet {
                    self.tabs.take_out(&sheet);
                }
            }
            Done::Hold { target, is_unsaved } => {
                self.tabs.hold_sheet(&self.subject(target), is_unsaved);
            }
            Done::Widen => self.tabs.widen(),
            Done::Split { target, pane } => {
                let pane = self.tabs.paned().panes().open()[pane].clone();
                self.tabs
                    .split_with(&self.subject(target), &pane, Side::Right);
            }
            Done::Follow { is_gone, is_alone } => {
                let parent = (!is_alone).then_some("root");
                let child = agent("child", "here", parent, is_gone);
                self.agents.insert("child".into(), child);
                self.tabs.follow(self.agents.values(), true);
            }
        }
    }
}

#[test]
fn a_narrow_window_has_the_same_in_sheets_as_the_original() {
    let stories = include_str!("original-tab-sheets.jsonl").lines();
    for (at, story) in stories.enumerate() {
        let story: Story = serde_json::from_str(story).unwrap();
        let mut own = Own::new();
        for (number, step) in story.steps.into_iter().enumerate() {
            let done = format!("{:?}", step.done);
            own.run(step.done);
            assert_eq!(
                seen(&own.tabs),
                step.seen,
                "story {at}, step {number}: {done}"
            );
        }
    }
}

#[test]
fn the_lines_of_a_file_are_known_while_it_is_in_a_sheet() {
    let mut tabs = tabs();
    let file = FileSpot::new("src/a.rs", Some(3), None).unwrap();
    let subject = Subject::File("src/a.rs".into());
    tabs.go_to_file_in_narrow(&file, None);
    assert_eq!(tabs.lines("src/a.rs"), file.lines());
    tabs.widen();
    assert!(tabs.has(&subject) && tabs.sheets().is_empty());
    assert_eq!(tabs.lines("src/a.rs"), file.lines());

    tabs.close(std::slice::from_ref(&subject));
    tabs.go_to_file_in_narrow(&file, None);
    tabs.close_sheet(&subject);
    assert_eq!(tabs.lines("src/a.rs"), None);
}

#[test]
fn what_is_in_a_sheet_stays_as_it_is() {
    let mut tabs = tabs();
    tabs.go_to(Subject::Agent("root".into()));
    let child = Subject::Agent("child".into());
    tabs.go_to_in_narrow(child.clone(), None, true);
    assert!(tabs.alive().any(|own| *own == child));
    assert!(tabs.agents().any(|own| own == "child"));
    assert_eq!(tabs.selected(), Some(&Subject::Agent("root".into())));
}
