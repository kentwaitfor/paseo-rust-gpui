//! The tabs of each workspace as they are kept for the next start, in Paseo's shape.
//!
//! The pane with the files and the changes is an [`Explorer`], and other tabs in it stay as they
//! were.

use std::collections::{BTreeMap, BTreeSet};

use paseo_client::subagents::SubagentKey;
use serde_json::{Map, Value, json};

use crate::draft_setup::DraftSetup;
use crate::explorer::{Explorer, ExplorerView};
use crate::key::WorkspaceKey;
use crate::paned_tabs::PanedTabs;
use crate::panes::{PaneId, Panes};
use crate::tabs::{ChangesTab, FileSpot, Lines, Subject, Tabs, WantedFile};
use crate::tree;

const VERSION: u32 = 2;
const LAYOUTS: &str = "layoutByWorkspace";
/// The agents that the user asked for.
const PINNED: &str = "pinnedAgentIdsByWorkspace";
/// What the user made of the sizes of panes.
const SIZES: &str = "splitSizesByWorkspace";
/// The pane for what the user wants beside the rest.
const SIDES: &str = "sidePaneIdByWorkspace";
/// From which tab another one was opened, by their names.
const PARENTS: &str = "parentTabIdByTabId";
const EXPLORER: &str = "explorer";
/// Which pane is the one with the files, by its present and its old name.
const EXPLORERS: [&str; 2] = [
    "explorerSidebarPaneIdByWorkspace",
    "explorerPaneIdByWorkspace",
];

/// How wide the user made it.
const EXPLORER_WIDTH: &str = "explorerSidebarWidthByWorkspace";
/// Where the pull request got its tab once.
const HAD_REQUEST: &str = "pullRequestTabAutoOpenedByWorkspace";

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
        let kept = self.panes(&id);
        let docked = self
            .explorer_pane(&id)
            .and_then(|pane| text_of(&pane["id"]));
        let layout = self.of(LAYOUTS, &id);
        let panes = tree::read(layout, docked.map(PaneId), self.of(SIZES, &id)).unwrap_or_default();
        let named = |id: &str| {
            let mut tabs = kept.iter().flat_map(|pane| items(&pane["tabs"]));
            tabs.find(|tab| tab["tabId"] == id).and_then(subject)
        };
        let parents = layout[PARENTS].as_object().into_iter().flatten();
        let parents =
            parents.filter_map(|(child, parent)| Some((named(child)?, named(parent.as_str()?)?)));
        let parents = parents.collect();
        let mut paned = PanedTabs::kept(
            panes,
            |id| {
                let Some(pane) = kept.iter().find(|pane| pane["id"] == *id.0) else {
                    return (Vec::new(), None);
                };
                let tabs = items(&pane["tabs"]);
                let selected = tabs.iter().find(|tab| tab["tabId"] == pane["focusedTabId"]);
                let open = tabs.iter().filter_map(subject).collect();
                (open, selected.and_then(subject))
            },
            parents,
        );
        if let Some(side) = text_of(self.of(SIDES, &id)) {
            paned.keep_side(PaneId(side));
        }
        let all = || kept.iter().flat_map(|pane| items(&pane["tabs"]));
        let mut lines = BTreeMap::new();
        for file in all().filter_map(|tab| file(&tab["target"])) {
            if let Some(own) = file.lines() {
                lines.entry(file.path().to_owned()).or_insert(own);
            }
        }
        let mut changed = BTreeMap::new();
        for tab in all() {
            if let (Some(Subject::Changes(own)), Some(file)) =
                (subject(tab), wanted_file(&tab["target"]))
            {
                changed.entry(own).or_insert(file);
            }
        }
        let setups = all().filter_map(setup).collect();
        let asked = items(self.of(PINNED, &id));
        let asked: BTreeSet<_> = asked.iter().filter_map(text_of).collect();
        let tabs = Tabs::kept(workspace.clone(), paned, asked, setups, lines, changed);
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
            if let Subject::File(_) | Subject::Changes(_) = subject {
                tab["target"] = target(subject, tabs);
            }
            tab["tabId"] = tab_id(subject).into();
            tab
        };
        let (paned, panes) = (tabs.paned(), tabs.paned().panes());
        let explorer = self.explorer_pane(&id).unwrap_or_else(|| new_explorer(now));
        let mut root = tree::write(panes.root(), &|pane| {
            if Some(pane) == panes.docked() {
                return explorer.clone();
            }
            let row: Vec<_> = paned.row(pane).iter().filter(|own| own.lasts()).collect();
            json!({
                "id": pane.0,
                "tabIds": row.iter().map(|subject| tab_id(subject)).collect::<Vec<_>>(),
                "tabs": row.iter().map(|subject| kept(subject)).collect::<Vec<_>>(),
                "focusedTabId": paned.kept_in(pane).map(tab_id),
            })
        });
        if panes.docked().is_none() {
            root = beside(root, explorer);
        }
        let mut layout = json!({ "root": root, "focusedPaneId": panes.focused().0 });
        let parents = paned.lasting_parents();
        let parents = parents.map(|(child, parent)| (tab_id(child), tab_id(parent).into()));
        let parents: Map<_, _> = parents.collect();
        if !parents.is_empty() {
            layout[PARENTS] = parents.into();
        }
        self.set(LAYOUTS, &id, Some(layout));
        let sizes = tree::sizes(panes);
        self.set(SIZES, &id, sizes);
        let side = paned.side().map(|side| side.0.clone().into());
        self.set(SIDES, &id, side);
        let asked: Vec<_> = tabs.asked().cloned().collect();
        self.set(PINNED, &id, (!asked.is_empty()).then(|| asked.into()));
        true
    }

    /// The files and the changes of a workspace as the user left them.
    pub fn explorer(&self, workspace: &WorkspaceKey) -> Explorer {
        let id = workspace.to_string();
        let width = self.of(EXPLORER_WIDTH, &id).as_f64();
        let width = width.filter(|width| *width > 0.);
        let width = width.map_or(Explorer::WIDTH, |width| width as f32);
        let had_request = *self.of(HAD_REQUEST, &id) == true;
        let Some(pane) = self.explorer_pane(&id) else {
            return Explorer {
                width,
                had_request,
                ..Explorer::default()
            };
        };
        let tabs = items(&pane["tabs"]);
        let view = |tab: &Value| ExplorerView::of(tab["target"]["kind"].as_str()?);
        let is_selected = |tab: &&Value| tab["tabId"] == pane["focusedTabId"];
        let selected = tabs.iter().find(is_selected).and_then(view);
        let mut views: Vec<_> = tabs.iter().filter_map(view).collect();
        views.dedup();
        Explorer {
            selected: selected.or(views.last().copied()),
            views,
            is_open: pane["hidden"] != true,
            width,
            had_request,
        }
    }

    /// Takes them over. `now` is in milliseconds since 1970. False if there is nothing new to write.
    pub fn keep_explorer(
        &mut self,
        workspace: &WorkspaceKey,
        explorer: &Explorer,
        now: i64,
    ) -> bool {
        let before = self.explorer(workspace);
        if before == *explorer {
            return false;
        }
        let id = workspace.to_string();
        if before.width != explorer.width {
            self.set(EXPLORER_WIDTH, &id, Some(explorer.width.into()));
        }
        if before.had_request != explorer.had_request {
            let had = explorer.had_request.then_some(Value::Bool(true));
            self.set(HAD_REQUEST, &id, had);
        }
        let had_pane = self.explorer_pane(&id);
        let mut pane = had_pane.clone().unwrap_or_else(|| new_explorer(now));
        let own = pane["id"].clone();
        for (at, view) in explorer.views.iter().enumerate() {
            let is_new = !before.views.contains(view);
            let Some(tabs) = pane["tabs"].as_array_mut().filter(|_| is_new) else {
                continue;
            };
            // Tabs that the port does not know can be among them.
            let is_last = at + 1 == explorer.views.len();
            let before = at.checked_sub(1).filter(|_| !is_last);
            let before = before.map(|at| explorer.views[at].kind());
            let is_before = |tab: &Value| tab["target"]["kind"].as_str() == before;
            let place = tabs.iter().position(is_before).filter(|_| before.is_some());
            tabs.insert(
                place.map_or(tabs.len(), |at| at + 1),
                explorer_tab(*view, now),
            );
        }
        let ids = items(&pane["tabs"]).iter();
        let ids: Vec<_> = ids.map(|tab| tab["tabId"].clone()).collect();
        pane["tabIds"] = ids.into();
        if before.selected != explorer.selected {
            let selected = |tab: &&Value| {
                let kind = explorer.selected.map(ExplorerView::kind);
                tab["target"]["kind"].as_str() == kind
            };
            let selected = items(&pane["tabs"]).iter().find(selected);
            pane["focusedTabId"] = selected.map_or(Value::Null, |tab| tab["tabId"].clone());
        }
        // Paseo writes this only while it is closed.
        match (explorer.is_open, pane.as_object_mut()) {
            (true, Some(pane)) => drop(pane.remove("hidden")),
            (false, _) => pane["hidden"] = true.into(),
            (true, None) => {}
        }
        if had_pane.is_none() {
            let main = json!({ "id": Panes::MAIN, "tabIds": [], "tabs": [], "focusedTabId": null });
            let mut layout = self.of(LAYOUTS, &id).clone();
            if layout["root"].is_null() {
                layout = json!({
                    "root": { "kind": "pane", "pane": main },
                    "focusedPaneId": Panes::MAIN,
                });
            }
            layout["root"] = beside(layout["root"].take(), pane);
            self.set(LAYOUTS, &id, Some(layout));
            return true;
        }
        let mut layout = self.of(LAYOUTS, &id).clone();
        replace(&mut layout["root"], &own, pane);
        self.set(LAYOUTS, &id, Some(layout));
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
        let explorer = self.explorer_pane(workspace);
        let explorer = explorer.as_ref().map(|pane| &pane["id"]);
        let mut panes = Vec::new();
        collect(&self.of(LAYOUTS, workspace)["root"], &mut panes);
        panes.retain(|pane| Some(&pane["id"]) != explorer);
        panes.into_iter().cloned().collect()
    }

    /// The pane with the files and the changes.
    fn explorer_pane(&self, workspace: &str) -> Option<Value> {
        let mut panes = Vec::new();
        collect(&self.of(LAYOUTS, workspace)["root"], &mut panes);
        let known = EXPLORERS.iter().map(|part| self.of(part, workspace));
        let mut ids = known.filter_map(Value::as_str).chain([EXPLORER]);
        ids.find_map(|id| panes.iter().find(|pane| pane["id"] == id))
            .map(|pane| (*pane).clone())
    }
}

/// Puts the pane with the files at the right of everything else.
fn beside(root: Value, explorer: Value) -> Value {
    // With two groups of one name, nobody could read it.
    let mut names = std::iter::once("workspace-root".to_owned())
        .chain((2..).map(|number| format!("workspace-root-{number}")));
    let name = names.find(|name| !has_group(&root, name));
    json!({ "kind": "group", "group": {
        "id": name,
        "direction": "horizontal",
        "children": [root, { "kind": "pane", "pane": explorer }],
        "sizes": [0.78, 0.22],
    } })
}

fn has_group(node: &Value, name: &str) -> bool {
    let group = &node["group"];
    let mut children = items(&group["children"]).iter();
    group["id"] == name || children.any(|child| has_group(child, name))
}

/// Puts a pane where the one with this id is.
fn replace(node: &mut Value, id: &Value, pane: Value) {
    if node["kind"] == "pane" {
        if node["pane"]["id"] == *id {
            node["pane"] = pane;
        }
        return;
    }
    if let Some(children) = node["group"]["children"].as_array_mut() {
        for child in children {
            replace(child, id, pane.clone());
        }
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
    let tab = |view| explorer_tab(view, now);
    json!({
        "id": EXPLORER,
        "tabIds": ["files", "changes_tree"],
        "tabs": [tab(ExplorerView::Files), tab(ExplorerView::Changes)],
        "focusedTabId": "changes_tree",
        "hidden": true,
    })
}

fn explorer_tab(view: ExplorerView, now: i64) -> Value {
    let kind = view.kind();
    json!({ "tabId": kind, "target": { "kind": kind }, "createdAt": now })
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
        "working_diff" => {
            text_of(&tab["tabId"]).map(|name| Subject::Changes(ChangesTab::named(&name)))
        }
        "setup" => text_of(&target["workspaceId"]).map(Subject::Setup),
        "commit_diff" => text_of(&target["sha"]).map(Subject::Commit),
        "browser" => text_of(&target["browserId"]).map(Subject::Browser),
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

fn wanted_file(target: &Value) -> Option<WantedFile> {
    let path = text_of(&target["focusPath"])?.replace('\\', "/");
    let at = target["focusRequestId"].as_f64();
    let at = at.map_or(0, |at| (at as i64).max(0));
    Some(WantedFile { path, at })
}

fn with_file(mut target: Value, file: Option<&WantedFile>) -> Value {
    if let Some(WantedFile { path, at }) = file {
        target["focusPath"] = path.as_str().into();
        if *at > 0 {
            target["focusRequestId"] = (*at).into();
        }
    }
    target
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
        Subject::Changes(own) => with_file(
            json!({ "kind": "working_diff" }),
            tabs.changed_files().get(own),
        ),
        Subject::Setup(id) => json!({ "kind": "setup", "workspaceId": id }),
        Subject::Commit(sha) => json!({ "kind": "commit_diff", "sha": sha }),
        Subject::Browser(id) => json!({ "kind": "browser", "browserId": id }),
        Subject::New(_) => json!({ "kind": "new_tab" }),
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
        Subject::Changes(own) => own.name().into(),
        Subject::Setup(id) => format!("setup_{id}"),
        Subject::Commit(sha) => format!("commit_diff_{sha}"),
        Subject::Browser(id) => format!("browser_{id}"),
        Subject::New(number) => format!("tab_{number}"),
    }
}
