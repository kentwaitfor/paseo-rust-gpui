//! Compares how the tabs of a workspace are kept with what the original app wrote and read.
//! `compare/record-layouts.mjs` recorded it.

use paseo_client::directory::Progress;
use paseo_client::subagents::SubagentKey;
use paseo_client::terminals::{List, Terminal};
use paseo_workspaces::{
    DraftSetup, FileSpot, HostId, Layouts, OpensRequest, PaneId, Subject, Tabs, WorkspaceKey,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    steps: Vec<Step>,
    kept: Value,
    /// The same tabs in panes beside each other.
    beside: Value,
    restored: Restored,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    Go(Target),
    Select(Target),
    Close(Target),
    Terminals(Vec<String>),
    /// A draft became this agent.
    Started(String, String),
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
enum Target {
    Agent {
        agent_id: String,
    },
    Terminal {
        terminal_id: String,
    },
    Draft {
        draft_id: String,
        setup: Option<Value>,
    },
    File {
        path: String,
        line_start: Option<u64>,
        line_end: Option<u64>,
    },
}

#[derive(Deserialize)]
struct Restored {
    open: Vec<String>,
    selected: Option<String>,
}

impl From<Target> for Subject {
    fn from(target: Target) -> Self {
        match target {
            Target::Agent { agent_id } => Self::Agent(agent_id),
            Target::Terminal { terminal_id } => Self::Terminal(terminal_id),
            Target::Draft { draft_id, .. } => Self::Draft(draft_id),
            Target::File { path, .. } => Self::File(path),
        }
    }
}

fn key() -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("host".into()),
        id: "here".into(),
    }
}

fn run(step: Step, tabs: &mut Tabs) {
    match step {
        Step::Go(Target::Draft { draft_id, setup }) => {
            let setup = setup.as_ref().and_then(DraftSetup::read);
            tabs.go_to_new(&draft_id, setup);
        }
        Step::Go(Target::File {
            path,
            line_start,
            line_end,
        }) => tabs.go_to_file(&FileSpot::new(&path, line_start, line_end).unwrap()),
        Step::Go(target) => tabs.go_to(target.into()),
        Step::Select(target) => tabs.select(&target.into()),
        Step::Close(target) => tabs.close(&[target.into()]),
        Step::Started(draft, agent) => tabs.started(&draft, &agent),
        Step::Terminals(ids) => {
            let terminal = |id: String| Terminal {
                name: id.clone(),
                id,
                title: None,
                mark: None,
            };
            let list = List {
                // The rest is still to come, so none of them closes.
                progress: Progress::Loading,
                terminals: ids.into_iter().map(terminal).collect(),
            };
            tabs.follow_terminals(&list, &[]);
        }
    }
}

fn name(subject: &Subject) -> String {
    match subject {
        Subject::Agent(id) => format!("agent_{id}"),
        Subject::Terminal(id) => format!("terminal_{id}"),
        Subject::Draft(id) => id.clone(),
        Subject::Subagent(_) => unreachable!("the stories have none"),
        Subject::File(path) => format!("file_{path}"),
        Subject::Changes(own) => own.name().into(),
        Subject::Commit(sha) => format!("commit_diff_{sha}"),
        Subject::Browser(id) => format!("browser_{id}"),
        Subject::Setup(id) => format!("setup_{id}"),
        Subject::View(view) => view.kind().into(),
        Subject::New(_) => "new".into(),
    }
}

fn written(layouts: &Layouts) -> Value {
    serde_json::from_str(&layouts.text()).unwrap()
}

/// Whether there is only the tab where the user picks what to open.
fn is_as_new(tabs: &Tabs) -> bool {
    matches!(tabs.open()[..], [Subject::New(_)])
}

#[test]
fn tabs_are_kept_as_in_the_original() {
    let stories = include_str!("original-layouts.jsonl").lines();
    for (at, story) in stories.enumerate() {
        let story: Story = serde_json::from_str(story).unwrap();
        let mut layouts = Layouts::read(None);
        let mut tabs = layouts.tabs(&key());
        assert!(!layouts.keep(&tabs, 0));
        for step in story.steps {
            run(step, &mut tabs);
        }
        if layouts.keep(&tabs, 0) {
            let kept = &written(&layouts)["state"]["layoutByWorkspace"]["host:here"];
            assert_eq!(kept, &story.kept, "story {at}");
        } else {
            assert!(is_as_new(&tabs), "story {at}");
        }
        let mut again = Layouts::read(Some(&layouts.text()));
        let restored = again.tabs(&key());
        assert_eq!(restored.open(), tabs.open(), "story {at}");
        for draft in tabs.drafts() {
            assert_eq!(restored.setup(draft), tabs.setup(draft), "story {at}");
        }
        assert!(!again.keep(&tabs, 0), "story {at}");
    }
}

#[test]
fn panes_beside_each_other_are_read() {
    let stories = include_str!("original-layouts.jsonl").lines();
    for (at, story) in stories.enumerate() {
        let story: Story = serde_json::from_str(story).unwrap();
        let kept = json!({
            "state": { "layoutByWorkspace": { "host:here": story.beside } },
            "version": 2,
        });
        let mut layouts = Layouts::read(Some(&kept.to_string()));
        let tabs = layouts.tabs(&key());
        // The recording leaves panes empty, which get a new tab as soon as they are shown.
        let old = |tab: &&Subject| !matches!(tab, Subject::New(_));
        let open: Vec<_> = tabs.open().iter().filter(old).map(name).collect();
        assert_eq!(open, story.restored.open, "story {at}");
        let selected = tabs.selected().filter(old).map(name);
        assert_eq!(selected, story.restored.selected, "story {at}");
    }
}

#[test]
fn what_the_port_does_not_use_stays() {
    let explorer = json!({
        "id": "pane_7", "tabIds": ["files"], "focusedTabId": "files",
        "tabs": [{ "tabId": "files", "target": { "kind": "files" }, "createdAt": 5 }],
    });
    let agent = json!({
        "tabId": "agent_a", "target": { "kind": "agent", "agentId": "a" }, "createdAt": 6,
        "state": { "newer": 1 },
    });
    let kept = json!({ "version": 2, "state": {
        "layoutByWorkspace": {
            "host:other": { "newer": true },
            "host:here": { "focusedPaneId": "main", "root": { "kind": "group", "group": {
                "id": "g", "direction": "horizontal", "sizes": [0.5, 0.5], "children": [
                    { "kind": "pane", "pane": explorer },
                    { "kind": "pane", "pane": {
                        "id": "main", "tabIds": ["agent_a"], "focusedTabId": "agent_a", "tabs": [agent],
                    } },
                ],
            } } },
        },
        "explorerPaneIdByWorkspace": { "host:here": "pane_7" },
        "explorerSidebarWidthByWorkspace": { "host:here": 300 },
    } });
    let mut layouts = Layouts::read(Some(&kept.to_string()));
    let mut tabs = layouts.tabs(&key());
    tabs.go_to(Subject::Agent("b".into()));
    assert!(layouts.keep(&tabs, 9));
    let now = &written(&layouts)["state"];
    assert_eq!(now["explorerSidebarWidthByWorkspace"]["host:here"], 300);
    assert_eq!(
        now["pinnedAgentIdsByWorkspace"],
        json!({ "host:here": ["b"] })
    );
    let layouts = &now["layoutByWorkspace"];
    assert_eq!(layouts["host:other"], json!({ "newer": true }));
    let panes = &layouts["host:here"]["root"]["group"]["children"];
    assert_eq!(panes[1]["pane"]["tabs"][0], agent);
    assert_eq!(panes[1]["pane"]["tabs"][1]["createdAt"], 9);
    assert_eq!(panes[0]["pane"], explorer);
}

fn docked(tabs: &Tabs) -> PaneId {
    tabs.paned().panes().docked().unwrap().clone()
}

/// What the explorer has, and which of it is to see.
fn beside(tabs: &Tabs) -> (Vec<String>, Option<String>) {
    let (paned, docked) = (tabs.paned(), docked(tabs));
    let row = paned.row(&docked).iter().map(name).collect();
    (row, paned.selected_in(&docked).map(name))
}

fn names(all: &[&str], shown: &str) -> (Vec<String>, Option<String>) {
    let all = all.iter().map(|name| (*name).into());
    (all.collect(), Some(shown.into()))
}

#[test]
fn the_files_and_changes_stay_as_the_user_left_them() {
    let mut layouts = Layouts::read(None);
    let mut tabs = layouts.tabs(&key());
    assert_eq!(
        beside(&tabs),
        names(&["files", "changes_tree"], "changes_tree")
    );
    assert!(!tabs.explorer().is_open);
    assert!(!layouts.keep(&tabs, 0));
    tabs.open_explorer(true);
    tabs.widen_explorer(300.);
    tabs.go_to(Subject::FILES);
    tabs.go_to(Subject::Agent("a".into()));
    assert!(layouts.keep(&tabs, 0));
    assert!(!layouts.keep(&tabs, 0));

    let mut again = Layouts::read(Some(&layouts.text()));
    let mut tabs = again.tabs(&key());
    assert_eq!(tabs.open(), [Subject::Agent("a".into())]);
    assert_eq!(beside(&tabs), names(&["files", "changes_tree"], "files"));
    assert!(tabs.explorer().is_open);
    assert_eq!(tabs.explorer().width, 300.);
    tabs.open_explorer(false);
    assert!(again.keep(&tabs, 0));

    let kept = &written(&again)["state"];
    assert_eq!(kept["explorerSidebarWidthByWorkspace"]["host:here"], 300.);
    let panes = &kept["layoutByWorkspace"]["host:here"]["root"]["group"]["children"];
    let tab = |kind: &str| json!({ "tabId": kind, "target": { "kind": kind }, "createdAt": 0 });
    let pane = json!({
        "id": "explorer", "tabIds": ["files", "changes_tree"], "focusedTabId": "files",
        "tabs": [tab("files"), tab("changes_tree")], "hidden": true,
    });
    assert_eq!(panes[1]["pane"], pane);
}

#[test]
fn an_agent_beside_the_files_comes_back_there() {
    let mut layouts = Layouts::read(None);
    let mut tabs = layouts.tabs(&key());
    let agent = Subject::Agent("a".into());
    tabs.go_to(agent.clone());
    let explorer = docked(&tabs);
    tabs.move_to(&agent, &explorer);
    assert!(is_as_new(&tabs));
    assert!(layouts.keep(&tabs, 0));
    let mut again = Layouts::read(Some(&layouts.text()));
    let tabs = again.tabs(&key());
    assert!(is_as_new(&tabs));
    let all = ["files", "changes_tree", "agent_a"];
    assert_eq!(beside(&tabs), names(&all, "agent_a"));
}

#[test]
fn other_tabs_beside_the_files_stay() {
    let tab =
        |id: &str, kind: &str| json!({ "tabId": id, "target": { "kind": kind }, "createdAt": 5 });
    let pane = json!({
        "id": "pane_7", "tabIds": ["files", "x"], "focusedTabId": "x",
        "tabs": [tab("files", "files"), tab("x", "launcher")],
    });
    let kept = json!({ "version": 2, "state": {
        "layoutByWorkspace": { "host:here": { "focusedPaneId": "main", "root": {
            "kind": "pane", "pane": pane,
        } } },
        "explorerSidebarPaneIdByWorkspace": { "host:here": "pane_7" },
    } });
    let mut layouts = Layouts::read(Some(&kept.to_string()));
    let mut tabs = layouts.tabs(&key());
    assert!(tabs.explorer().is_open);
    assert_eq!(beside(&tabs), names(&["files"], "files"));
    tabs.go_to(Subject::CHANGES_TREE);
    assert!(layouts.keep(&tabs, 9));
    let now = &written(&layouts)["state"]["layoutByWorkspace"]["host:here"]["root"];
    let now = &now["group"]["children"][1]["pane"];
    assert_eq!(now["tabIds"], json!(["files", "x", "changes_tree"]));
    assert_eq!(now["focusedTabId"], "changes_tree");
    assert_eq!(now["tabs"][1], tab("x", "launcher"));
    assert_eq!(now["tabs"][2]["createdAt"], 9);
}

#[test]
fn a_layout_without_a_place_for_the_files_gets_one() {
    let pane = |id: &str, agent: &str| {
        let tab = format!("agent_{agent}");
        json!({ "kind": "pane", "pane": {
            "id": id, "tabIds": [tab], "focusedTabId": tab, "tabs": [
                { "tabId": tab, "target": { "kind": "agent", "agentId": agent }, "createdAt": 5 },
            ],
        } })
    };
    let kept = json!({ "version": 2, "state": { "layoutByWorkspace": { "host:here": {
        "focusedPaneId": "pane_1", "root": { "kind": "group", "group": {
            "id": "workspace-root", "direction": "horizontal", "sizes": [0.5, 0.5],
            "children": [pane("main", "a"), pane("pane_1", "b")],
        } },
    } } } });
    let read = || Layouts::read(Some(&kept.to_string()));
    let all = |layouts: &Layouts| {
        let mut again = Layouts::read(Some(&layouts.text()));
        let tabs = again.tabs(&key());
        let panes = tabs.paned().panes().open().len();
        (tabs.open().iter().map(name).collect::<Vec<_>>(), panes)
    };
    let mut layouts = read();
    let mut tabs = layouts.tabs(&key());
    // The original puts the new pane there, and then the first one has the focus.
    assert_eq!(tabs.selected(), Some(&Subject::Agent("a".into())));
    tabs.go_to(Subject::Setup("here".into()));
    assert!(layouts.keep(&tabs, 0));
    let kept = ["agent_a", "setup_here", "agent_b"].map(String::from);
    assert_eq!(all(&layouts), (kept.to_vec(), 2));
    // Once more, now that it has one.
    tabs.go_to(Subject::Agent("c".into()));
    assert!(layouts.keep(&tabs, 0));
    assert_eq!(all(&layouts).0.len(), 4);

    let mut layouts = read();
    let mut tabs = layouts.tabs(&key());
    assert!(!tabs.explorer().is_open);
    tabs.open_explorer(true);
    assert!(layouts.keep(&tabs, 0));
    assert_eq!(all(&layouts), (vec![kept[0].clone(), kept[2].clone()], 2));
    let again = Layouts::read(Some(&layouts.text())).tabs(&key());
    assert_eq!(again.explorer(), tabs.explorer());
    assert_eq!(beside(&again), beside(&tabs));
}

#[test]
fn a_pull_request_gets_a_tab_after_the_changes_once() {
    let mut layouts = Layouts::read(None);
    let mut tabs = layouts.tabs(&key());
    tabs.go_to(Subject::FILES);
    assert!(tabs.found_request(OpensRequest::Explorer));
    let three = ["files", "changes_tree", "pull_request"];
    assert_eq!(beside(&tabs), names(&three, "files"));
    assert!(layouts.keep(&tabs, 0));

    let mut again = Layouts::read(Some(&layouts.text())).tabs(&key());
    assert_eq!(beside(&again), beside(&tabs));
    again.close(&[Subject::PULL_REQUEST]);
    assert!(!again.found_request(OpensRequest::Explorer));
    assert_eq!(beside(&again).0.len(), 2);
    let kept = &written(&layouts)["state"]["pullRequestTabAutoOpenedByWorkspace"];
    assert_eq!(*kept, json!({ "host:here": true }));
}

#[test]
fn a_pull_request_goes_between_tabs_that_are_there() {
    let tab = |kind: &str| json!({ "tabId": kind, "target": { "kind": kind }, "createdAt": 5 });
    let kept = json!({ "version": 2, "state": {
        "layoutByWorkspace": { "host:here": { "focusedPaneId": "main", "root": {
            "kind": "pane", "pane": {
                "id": "explorer", "tabIds": ["changes_tree", "files"], "focusedTabId": "files",
                "tabs": [tab("changes_tree"), tab("files")],
            },
        } } },
        "explorerSidebarPaneIdByWorkspace": { "host:here": "explorer" },
    } });
    let mut layouts = Layouts::read(Some(&kept.to_string()));
    let mut tabs = layouts.tabs(&key());
    assert!(tabs.found_request(OpensRequest::Explorer));
    assert!(layouts.keep(&tabs, 5));
    let now = &written(&layouts)["state"]["layoutByWorkspace"]["host:here"]["root"];
    assert_eq!(
        now["group"]["children"][1]["pane"]["tabIds"],
        json!(["changes_tree", "pull_request", "files"])
    );
}

#[test]
fn what_can_not_be_read_counts_as_nothing() {
    let layout = r#"{ "host:here": { "root": 7, "focusedPaneId": [] } }"#;
    for text in [
        "",
        "[]",
        r#"{ "state": 1, "version": 2 }"#,
        r#"{ "state": { "layoutByWorkspace": 3 }, "version": 2 }"#,
        &format!(r#"{{ "state": {{ "layoutByWorkspace": {layout} }}, "version": 2 }}"#),
    ] {
        let mut layouts = Layouts::read(Some(text));
        let mut tabs = layouts.tabs(&key());
        assert!(is_as_new(&tabs), "{text}");
        tabs.go_to(Subject::Terminal("t".into()));
        assert!(layouts.keep(&tabs, 0));
        assert_eq!(layouts.tabs(&key()).open(), tabs.open(), "{text}");
    }
}

#[test]
fn the_tab_of_a_providers_subagent_comes_back() {
    let subagent = Subject::Subagent(SubagentKey {
        agent: "a".into(),
        id: "tool é".into(),
    });
    let mut tabs = Tabs::new(key());
    tabs.go_to(subagent.clone());
    let mut layouts = Layouts::default();
    assert!(layouts.keep(&tabs, 5));
    let pane = &written(&layouts)["state"]["layoutByWorkspace"]["host:here"]["root"]["group"]["children"]
        [0]["pane"];
    assert_eq!(pane["focusedTabId"], "provider_subagent_1_a_6_tool é");
    assert_eq!(
        pane["tabs"][0]["target"],
        json!({ "kind": "provider_subagent", "parentAgentId": "a", "subagentId": "tool é" })
    );
    let mut again = Layouts::read(Some(&layouts.text()));
    assert_eq!(again.tabs(&key()).open(), [subagent]);
}

#[test]
fn web_pages_are_kept_under_their_own_names() {
    let mut layouts = Layouts::read(None);
    let mut tabs = layouts.tabs(&key());
    tabs.go_to(Subject::Browser("page".into()));
    assert!(layouts.keep(&tabs, 5));
    let pane = &written(&layouts)["state"]["layoutByWorkspace"]["host:here"]["root"]["group"]["children"]
        [0]["pane"];
    let tab = json!({
        "tabId": "browser_page", "target": { "kind": "browser", "browserId": "page" }, "createdAt": 5,
    });
    assert_eq!(pane["tabs"], json!([tab]));
    assert_eq!(pane["focusedTabId"], "browser_page");
    let mut again = Layouts::read(Some(&layouts.text()));
    assert_eq!(again.tabs(&key()).open(), tabs.open());
}
