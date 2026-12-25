//! The tabs of each workspace as they are kept for the next start, in Paseo's shape.
//!
//! Paseo can put several panes beside each other. Here all tabs are in the main one, and those of
//! other panes move there. The pane with the files and the changes stays as it was.

use std::collections::{BTreeMap, BTreeSet};

use paseo_client::subagents::SubagentKey;
use serde_json::{Map, Value, json};

use crate::draft_setup::DraftSetup;
use crate::key::WorkspaceKey;
use crate::tabs::{FileSpot, Lines, Subject, Tabs};

const VERSION: u32 = 2;
const LAYOUTS: &str = "layoutByWorkspace";
/// The agents that the user asked for.
const PINNED: &str = "pinnedAgentIdsByWorkspace";
const MAIN: &str = "main";
const EXPLORER: &str = "explorer";
/// Which pane is the one with the files, by its present and its old name.
const EXPLORERS: [&str; 2] = [
    "explorerSidebarPaneIdByWorkspace",
    "explorerPaneIdByWorkspace",
];

/// What is kept of all workspaces.
#[derive(Debug, Default)]
pub struct Layouts {
    /// With everything that Paseo keeps there and the port does not use yet.
    state: Map<String, Value>,
    /// As they were read or written last.
    known: BTreeMap<WorkspaceKey, Tabs>,
}

impl Layouts {
    /// What Paseo calls it.
    pub const NAME: &str = "workspace-layout-state";

    /// Starts with nothing if this is not what this version writes.
    pub fn read(text: Option<&str>) -> Self {
        let kept: Value = text
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        let state = match (kept["version"] == VERSION, &kept["state"]) {
            (true, Value::Object(state)) => state.clone(),
            _ => Map::new(),
        };
        Self {
            state,
            known: BTreeMap::new(),
        }
    }

    pub fn text(&self) -> String {
        json!({ "state": self.state, "version": VERSION }).to_string()
    }

    /// The tabs of a workspace as the user left them, or none.
    pub fn tabs(&mut self, workspace: &WorkspaceKey) -> Tabs {
        let id = workspace.to_string();
        let panes = self.panes(&id);
        let layout = &self.of(LAYOUTS, &id);
        let is_seen = |pane: &&Value| pane["hidden"] != true;
        let focused = panes
            .iter()
            .filter(is_seen)
            .find(|pane| pane["id"] == layout["focusedPaneId"])
            .or_else(|| panes.iter().find(is_seen))
            .or(panes.first());
        let selected = focused.and_then(|pane| {
            let tabs = pane["tabs"].as_array()?;
            let own = tabs.iter().find(|tab| tab["tabId"] == pane["focusedTabId"]);
            own.and_then(subject)
                .or_else(|| tabs.iter().rev().find_map(subject))
        });
        let mut open: Vec<Subject> = Vec::new();
        let mut lines = BTreeMap::new();
        for tab in panes.iter().flat_map(|pane| items(&pane["tabs"])) {
            let Some(subject) = subject(tab).filter(|subject| !open.contains(subject)) else {
                continue;
            };
            if let Some(file) = file(&tab["target"])
                && let Some(own) = file.lines()
            {
                lines.insert(file.path().to_owned(), own);
            }
            open.push(subject);
        }
        let setups = panes.iter().flat_map(|pane| items(&pane["tabs"]));
        let setups = setups.filter_map(setup).collect();
        let asked = items(self.of(PINNED, &id));
        let asked: BTreeSet<_> = asked.iter().filter_map(text_of).collect();
        let tabs = Tabs::kept(workspace.clone(), open, selected, asked, setups, lines);
        self.known.insert(workspace.clone(), tabs.clone());
        tabs
    }

    /// Takes over the tabs of a workspace. `now` is in milliseconds since 1970. False if there is
    /// nothing new to write.
    pub fn keep(&mut self, tabs: &Tabs, now: i64) -> bool {
        let workspace = tabs.workspace();
        if self
            .known
            .get(workspace)
            .is_some_and(|known| known.is_kept_as(tabs))
        {
            return false;
        }
        self.known.insert(workspace.clone(), tabs.clone());
        let id = workspace.to_string();
        let before = self.panes(&id);
        let before: Vec<_> = before
            .iter()
            .flat_map(|pane| items(&pane["tabs"]))
            .collect();
        let kept = |subject: &Subject| {
            let own = before
                .iter()
                .find(|tab| self::subject(tab).as_ref() == Some(subject));
            // It may have been under another name in another pane.
            let mut tab = own.map_or_else(
                || json!({ "target": target(subject, tabs), "createdAt": now }),
                |tab| (*tab).clone(),
            );
            if let Subject::File(_) = subject {
                tab["target"] = target(subject, tabs);
            }
            tab["tabId"] = tab_id(subject).into();
            tab
        };
        let open: Vec<_> = tabs.open().iter().map(kept).collect();
        let explorer = self.explorer(&id).unwrap_or_else(|| new_explorer(now));
        let layout = json!({
            "root": { "kind": "group", "group": {
                "id": "workspace-root",
                "direction": "horizontal",
                "children": [
                    { "kind": "pane", "pane": {
                        "id": MAIN,
                        "tabIds": tabs.open().iter().map(tab_id).collect::<Vec<_>>(),
                        "tabs": open,
                        "focusedTabId": tabs.selected().map(tab_id),
                    } },
                    { "kind": "pane", "pane": explorer },
                ],
                "sizes": [0.78, 0.22],
            } },
            "focusedPaneId": MAIN,
        });
        self.set(LAYOUTS, &id, Some(layout));
        let asked: Vec<_> = tabs.asked().cloned().collect();
        self.set(PINNED, &id, (!asked.is_empty()).then(|| asked.into()));
        true
    }

    fn of(&self, part: &str, workspace: &str) -> &Value {
        let part = self.state.get(part).unwrap_or(&Value::Null);
        &part[workspace]
    }

    fn set(&mut self, part: &str, workspace: &str, value: Option<Value>) {
        let all = self.state.entry(part).or_insert_with(|| json!({}));
        if !all.is_object() {
            *all = json!({});
        }
        if let Some(all) = all.as_object_mut() {
            match value {
                Some(value) => all.insert(workspace.into(), value),
                None => all.remove(workspace),
            };
        }
    }

    /// Those for the work, from left to right.
    fn panes(&self, workspace: &str) -> Vec<Value> {
        let explorer = self.explorer(workspace);
        let explorer = explorer.as_ref().map(|pane| &pane["id"]);
        let mut panes = Vec::new();
        collect(&self.of(LAYOUTS, workspace)["root"], &mut panes);
        panes.retain(|pane| Some(&pane["id"]) != explorer);
        panes.into_iter().cloned().collect()
    }

    /// The pane with the files and the changes.
    fn explorer(&self, workspace: &str) -> Option<Value> {
        let mut panes = Vec::new();
        collect(&self.of(LAYOUTS, workspace)["root"], &mut panes);
        let known = EXPLORERS.iter().map(|part| self.of(part, workspace));
        let mut ids = known.filter_map(Value::as_str).chain([EXPLORER]);
        ids.find_map(|id| panes.iter().find(|pane| pane["id"] == id))
            .map(|pane| (*pane).clone())
    }
}

fn collect<'a>(node: &'a Value, panes: &mut Vec<&'a Value>) {
    if node["kind"] == "pane" {
        panes.push(&node["pane"]);
    }
    for child in items(&node["group"]["children"]) {
        collect(child, panes);
    }
}

fn items(list: &Value) -> &[Value] {
    list.as_array().map_or(&[], Vec::as_slice)
}

fn text_of(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.into())
}

/// As the original has it before anybody opens it.
fn new_explorer(now: i64) -> Value {
    let tab = |kind: &str| json!({ "tabId": kind, "target": { "kind": kind }, "createdAt": now });
    json!({
        "id": EXPLORER,
        "tabIds": ["files", "changes_tree"],
        "tabs": [tab("files"), tab("changes_tree")],
        "focusedTabId": "changes_tree",
        "hidden": true,
    })
}

/// What a kept tab is about. `None` for what the port has no tab for.
fn subject(tab: &Value) -> Option<Subject> {
    let target = &tab["target"];
    match target["kind"].as_str()? {
        "agent" => text_of(&target["agentId"]).map(Subject::Agent),
        "terminal" => text_of(&target["terminalId"]).map(Subject::Terminal),
        "draft" => text_of(&target["draftId"]).map(Subject::Draft),
        "provider_subagent" => {
            let agent = text_of(&target["parentAgentId"])?;
            let id = text_of(&target["subagentId"])?;
            Some(Subject::Subagent(SubagentKey { agent, id }))
        }
        _ => file(target).map(|file| Subject::File(file.path().into())),
    }
}

/// What the agent of a kept draft starts with, by the draft's name.
fn setup(tab: &Value) -> Option<(String, DraftSetup)> {
    let Subject::Draft(id) = subject(tab)? else {
        return None;
    };
    Some((id, DraftSetup::read(&tab["target"]["setup"])?))
}

fn file(target: &Value) -> Option<FileSpot> {
    // Paseo rounds numbers down.
    let number = |name: &str| target[name].as_f64().map(|number| number as u64);
    let is_file = target["kind"] == "file";
    let path = target["path"].as_str().filter(|_| is_file)?;
    FileSpot::new(path, number("lineStart"), number("lineEnd"))
}

fn with_lines(mut target: Value, lines: Option<Lines>) -> Value {
    if let Some(Lines { start, end }) = lines {
        target["lineStart"] = start.into();
        if let Some(end) = end {
            target["lineEnd"] = end.into();
        }
    }
    target
}

fn target(subject: &Subject, tabs: &Tabs) -> Value {
    match subject {
        Subject::Agent(id) => json!({ "kind": "agent", "agentId": id }),
        Subject::Terminal(id) => json!({ "kind": "terminal", "terminalId": id }),
        Subject::Draft(id) => match tabs.setup(id) {
            Some(setup) => json!({ "kind": "draft", "draftId": id, "setup": setup.write() }),
            None => json!({ "kind": "draft", "draftId": id }),
        },
        Subject::Subagent(SubagentKey { agent, id }) => {
            json!({ "kind": "provider_subagent", "parentAgentId": agent, "subagentId": id })
        }
        Subject::File(path) => {
            with_lines(json!({ "kind": "file", "path": path }), tabs.lines(path))
        }
    }
}

fn tab_id(subject: &Subject) -> String {
    match subject {
        Subject::Agent(id) => format!("agent_{id}"),
        Subject::Terminal(id) => format!("terminal_{id}"),
        Subject::Draft(id) => id.clone(),
        Subject::Subagent(SubagentKey { agent, id }) => {
            let length = |text: &str| text.encode_utf16().count();
            let (own, parent) = (length(id), length(agent));
            format!("provider_subagent_{parent}_{agent}_{own}_{id}")
        }
        Subject::File(path) => format!("file_{path}"),
    }
}
