//! Compares in which pane something opens with what the original app did.
//! `compare/record-side-pane.mjs` recorded it.

use std::collections::{BTreeMap, BTreeSet};

use paseo_workspaces::{
    Direction, FileSpot, HostId, Layouts, Node, OpensIn, PaneId, Side, Subject, Tabs, WantedFile,
    Wish, WorkspaceKey,
};
use serde::Deserialize;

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
    Open {
        target: Target,
        is_beside: bool,
        parent: Option<Target>,
    },
    /// The user picks it in a list.
    Look {
        target: Target,
        is_beside: bool,
    },
    Beside {
        target: Target,
        parent: Option<Target>,
    },
    Close {
        target: Target,
    },
    ClosePane {
        pane: usize,
    },
    Select {
        target: Target,
    },
    Move {
        target: Target,
        pane: usize,
    },
    /// The user wants another tab with all changes.
    Diff {
        pane: usize,
    },
    Split {
        pane: usize,
    },
    Unsaved {
        target: Target,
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
        line_start: Option<u64>,
    },
    WorkingDiff {
        focus_path: Option<String>,
        focus_request_id: Option<i64>,
        /// Only of one that is open: how many of them come before it.
        at: Option<usize>,
    },
}

impl From<Target> for Wish {
    fn from(target: Target) -> Self {
        match target {
            Target::Agent { agent_id } => Self::Other(Subject::Agent(agent_id)),
            Target::Terminal { terminal_id } => Self::Other(Subject::Terminal(terminal_id)),
            Target::File { path, line_start } => {
                Self::File(FileSpot::new(&path, line_start, None).unwrap())
            }
            Target::WorkingDiff {
                focus_path,
                focus_request_id,
                ..
            } => {
                let file = focus_path.zip(focus_request_id);
                Self::Changes(file.map(|(path, at)| WantedFile { path, at }))
            }
        }
    }
}

#[derive(Debug, PartialEq, Deserialize)]
struct Seen {
    panes: Vec<SeenPane>,
    focused: usize,
    /// The pane that stays for what opens beside.
    side: Option<usize>,
    parents: BTreeMap<String, String>,
    drawn: Drawn,
}

#[derive(Debug, PartialEq, Deserialize)]
struct SeenPane {
    tabs: Vec<String>,
    selected: String,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(untagged)]
enum Drawn {
    Group {
        direction: String,
        parts: Vec<Drawn>,
        sizes: Vec<f64>,
    },
    Pane(String),
}

fn drawn(node: &Node) -> Drawn {
    match node {
        Node::Pane(_) => Drawn::Pane("pane".into()),
        Node::Group(group) => {
            let parts = group.parts();
            Drawn::Group {
                direction: match group.direction() {
                    Direction::Row => "horizontal".into(),
                    Direction::Column => "vertical".into(),
                },
                parts: parts.iter().map(|part| drawn(&part.node)).collect(),
                sizes: parts.iter().map(|part| part.share).collect(),
            }
        }
    }
}

fn changes(tabs: &Tabs) -> Vec<&Subject> {
    let all = tabs.paned().all();
    all.filter(|own| matches!(own, Subject::Changes(_)))
        .collect()
}

fn name(subject: &Subject, tabs: &Tabs) -> String {
    match subject {
        Subject::Agent(id) => format!("agent_{id}"),
        Subject::Terminal(id) => format!("terminal_{id}"),
        Subject::File(path) => format!("file_{path}"),
        Subject::View(view) => view.kind().into(),
        Subject::Changes(own) => {
            let at = changes(tabs).iter().position(|other| *other == subject);
            let file = tabs.changed_files().get(own);
            let file = file.map(|file| format!("_{}", file.path));
            format!("working_diff_{}{}", at.unwrap(), file.unwrap_or_default())
        }
        Subject::New(_) => "new_tab_".into(),
        other => unreachable!("no story has {other:?}"),
    }
}

fn seen(tabs: &Tabs) -> Seen {
    let paned = tabs.paned();
    let name = |own: &Subject| name(own, tabs);
    let panes = paned.panes().open();
    let place = |own: &PaneId| panes.iter().position(|pane| *pane == own);
    let pane = |pane: &&PaneId| SeenPane {
        tabs: paned.row(pane).iter().map(name).collect(),
        selected: name(paned.selected_in(pane).unwrap()),
    };
    let parents = paned
        .all()
        .filter_map(|own| Some((name(own), name(paned.parent_of(own)?))));
    Seen {
        panes: panes.iter().map(pane).collect(),
        focused: place(paned.panes().focused()).unwrap(),
        side: paned.side().and_then(place),
        parents: parents.collect(),
        drawn: drawn(&paned.panes().canvas()),
    }
}

fn key() -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("host".into()),
        id: "here".into(),
    }
}

fn start() -> Tabs {
    let mut tabs = Tabs::new(key());
    tabs.go_to(Subject::Agent("a".into()));
    tabs
}

/// Of something that is open.
fn subject(target: Target, tabs: &Tabs) -> Subject {
    if let Target::WorkingDiff { at: Some(at), .. } = target {
        return changes(tabs)[at].clone();
    }
    match Wish::from(target) {
        Wish::File(file) => Subject::File(file.path().into()),
        Wish::Changes(_) => unreachable!("they have numbers"),
        Wish::Other(subject) => subject,
    }
}

fn run(done: Done, tabs: &mut Tabs, unsaved: &mut BTreeSet<String>) {
    let place = |is_beside| match is_beside {
        true => OpensIn::Side,
        false => OpensIn::Main,
    };
    let pane = |at: usize, tabs: &Tabs| tabs.paned().panes().open()[at].clone();
    match done {
        Done::Open {
            target,
            is_beside,
            parent,
        } => {
            let parent = parent.map(|own| subject(own, tabs));
            tabs.open_in(place(is_beside), &target.into(), parent.as_ref());
        }
        Done::Look { target, is_beside } => {
            tabs.look_in(place(is_beside), &target.into(), |file| {
                !unsaved.contains(file)
            });
        }
        Done::Beside { target, parent } => {
            let parent = parent.map(|own| subject(own, tabs));
            tabs.open_beside(&target.into(), parent.as_ref());
        }
        Done::Close { target } => tabs.close(&[subject(target, tabs)]),
        Done::ClosePane { pane: at } => tabs.close_pane(&pane(at, tabs)),
        Done::Select { target } => tabs.select(&subject(target, tabs)),
        Done::Move { target, pane: at } => tabs.move_to(&subject(target, tabs), &pane(at, tabs)),
        Done::Diff { pane: at } => tabs.go_to_in(&pane(at, tabs), &tabs.new_changes()),
        Done::Split { pane: at } => drop(tabs.split(&pane(at, tabs), Side::Below)),
        Done::Unsaved { target } => {
            if let Subject::File(path) = subject(target, tabs) {
                unsaved.insert(path);
            }
        }
    }
    // It is gone with its tab.
    unsaved.retain(|path| tabs.has(&Subject::File(path.clone())));
}

#[test]
fn everything_opens_in_the_same_pane_as_in_the_original() {
    let stories = include_str!("original-side-pane.jsonl").lines();
    for (at, story) in stories.enumerate() {
        let story: Story = serde_json::from_str(story).unwrap();
        let (mut tabs, mut unsaved) = (start(), BTreeSet::new());
        for (number, step) in story.steps.into_iter().enumerate() {
            let done = format!("{:?}", step.done);
            run(step.done, &mut tabs, &mut unsaved);
            assert_eq!(seen(&tabs), step.seen, "story {at}, step {number}: {done}");
        }
    }
}

#[test]
fn the_pane_at_the_side_is_the_same_after_the_next_start() {
    let mut layouts = Layouts::read(None);
    let mut tabs = layouts.tabs(&key());
    let file = Wish::File(FileSpot::new("src/a.rs", None, None).unwrap());
    tabs.open_in(OpensIn::Side, &file, None);
    let side = tabs.paned().side().unwrap().clone();
    assert!(layouts.keep(&tabs, 0));
    assert!(layouts.text().contains("sidePaneIdByWorkspace"));

    let mut again = Layouts::read(Some(&layouts.text()));
    let mut tabs = again.tabs(&key());
    assert_eq!(tabs.paned().side(), Some(&side));
    tabs.close_pane(&side);
    assert_eq!(tabs.paned().side(), None);
    assert!(again.keep(&tabs, 0));
    let mut last = Layouts::read(Some(&again.text()));
    assert_eq!(last.tabs(&key()).paned().side(), None);
}
