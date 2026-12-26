//! Compares where tabs are in panes, and how they are kept, with what the original app did.
//! `compare/record-paned-tabs.mjs` recorded it.

use std::collections::BTreeMap;

use paseo_client::directory::Progress;
use paseo_client::terminals::{List, Terminal};
use paseo_workspaces::{
    DropPlace, HostId, Insertion, Layouts, PaneId, Side, Subject, TabDrop, TabPlace, Tabs,
    WorkspaceKey,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    begin: Seen,
    steps: Vec<Step>,
    kept: Value,
    restored: Seen,
}

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    done: Done,
    seen: Seen,
}

/// Panes have their number in the order in which they are read.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Done {
    Go {
        target: Target,
    },
    GoIn {
        target: Target,
        pane: usize,
    },
    /// The user came from the other one.
    GoFrom {
        target: Target,
        parent: Target,
    },
    New {
        pane: usize,
    },
    Terminals {
        ids: Vec<String>,
    },
    Select {
        target: Target,
    },
    Close {
        target: Target,
    },
    /// The one of this subject that closed last.
    Reopen {
        target: Target,
    },
    /// The second one takes over the tab of the first one.
    TakeOver {
        target: Target,
        by: Target,
    },
    /// The same for an agent, as if the first one were its draft.
    Replace {
        target: Target,
        by: Target,
    },
    Split {
        pane: usize,
        position: Position,
    },
    SplitWith {
        target: Target,
        pane: usize,
        position: Position,
    },
    Move {
        target: Target,
        pane: usize,
    },
    Order {
        pane: usize,
        targets: Vec<Target>,
    },
    Focus {
        pane: usize,
    },
    ClosePane {
        pane: usize,
    },
}

#[derive(Debug, Clone, Deserialize)]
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
    File {
        path: String,
    },
    /// They have their number in the order in which they come.
    #[serde(rename = "new_tab")]
    New {
        number: usize,
    },
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Position {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Seen {
    panes: Vec<SeenPane>,
    focused: usize,
    parents: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq, Deserialize)]
struct SeenPane {
    tabs: Vec<String>,
    selected: String,
}

/// The new tabs by their numbers.
#[derive(Default)]
struct News(Vec<Subject>);

impl News {
    fn subject(&self, target: Target) -> Subject {
        match target {
            Target::Agent { agent_id } => Subject::Agent(agent_id),
            Target::Terminal { terminal_id } => Subject::Terminal(terminal_id),
            Target::File { path } => Subject::File(path),
            Target::New { number } => self.0[number].clone(),
        }
    }

    fn name(&mut self, subject: &Subject) -> String {
        if !matches!(subject, Subject::New(_)) {
            return name(subject);
        }
        let known = self.0.iter().position(|own| own == subject);
        let number = known.unwrap_or_else(|| {
            self.0.push(subject.clone());
            self.0.len() - 1
        });
        format!("new_{number}")
    }

    fn seen(&mut self, tabs: &Tabs) -> Seen {
        let paned = tabs.paned();
        let panes = paned.panes().open();
        let focused = paned.panes().focused();
        let focused = panes.iter().position(|pane| *pane == focused);
        let pane = |pane: &&PaneId| SeenPane {
            tabs: paned.row(pane).iter().map(|tab| self.name(tab)).collect(),
            selected: self.name(paned.selected_in(pane).unwrap()),
        };
        let panes = panes.iter().map(pane).collect();
        let open = paned.all();
        let parents = open.filter_map(|own| Some((own, paned.parent_of(own)?)));
        Seen {
            panes,
            focused: focused.unwrap(),
            parents: parents
                .map(|(own, parent)| (self.name(own), self.name(parent)))
                .collect(),
        }
    }
}

impl From<Position> for Side {
    fn from(position: Position) -> Self {
        match position {
            Position::Left => Self::Left,
            Position::Right => Self::Right,
            Position::Top => Self::Above,
            Position::Bottom => Self::Below,
        }
    }
}

fn key() -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("host".into()),
        id: "here".into(),
    }
}

fn name(subject: &Subject) -> String {
    match subject {
        Subject::Agent(id) => format!("agent_{id}"),
        Subject::Terminal(id) => format!("terminal_{id}"),
        Subject::File(path) => format!("file_{path}"),
        Subject::View(view) => view.kind().into(),
        other => unreachable!("no story has {other:?}"),
    }
}

fn agent(id: &str) -> Subject {
    Subject::Agent(id.into())
}

fn terminals(ids: Vec<String>) -> List {
    let terminal = |id: String| Terminal {
        name: id.clone(),
        id,
        title: None,
        mark: None,
    };
    List {
        // The rest is still to come, so none of them closes.
        progress: Progress::Loading,
        terminals: ids.into_iter().map(terminal).collect(),
    }
}

type Closed = BTreeMap<Subject, TabPlace>;

fn run(done: Done, tabs: &mut Tabs, news: &News, closed: &mut Closed) {
    let panes: Vec<PaneId> = (tabs.paned().panes().open().into_iter().cloned()).collect();
    match done {
        Done::Go { target } => tabs.go_to(news.subject(target)),
        Done::GoIn { target, pane } => tabs.go_to_in(&panes[pane], &news.subject(target)),
        Done::GoFrom { target, parent } => {
            tabs.go_to_from(&news.subject(parent), news.subject(target));
        }
        Done::New { pane } => {
            tabs.go_to_new_tab(&panes[pane]);
        }
        Done::Terminals { ids } => tabs.follow_terminals(&terminals(ids), &[]),
        Done::Select { target } => tabs.select(&news.subject(target)),
        Done::Close { target } => {
            let subject = news.subject(target);
            if !matches!(subject, Subject::New(_)) {
                closed.insert(subject.clone(), tabs.place_of(&subject).unwrap());
            }
            tabs.close(&[subject]);
        }
        Done::Reopen { target } => {
            let subject = news.subject(target);
            tabs.put_back(&subject, &closed[&subject]);
        }
        Done::TakeOver { target, by } => tabs.replace(&news.subject(target), &news.subject(by)),
        Done::Replace { target, by } => tabs.convert(&news.subject(target), &news.subject(by)),
        Done::Split { pane, position } => {
            tabs.split(&panes[pane], position.into());
        }
        Done::SplitWith {
            target,
            pane,
            position,
        } => {
            tabs.split_with(&news.subject(target), &panes[pane], position.into());
        }
        Done::Move { target, pane } => tabs.move_to(&news.subject(target), &panes[pane]),
        Done::Order { pane, targets } => {
            let order: Vec<_> = targets
                .into_iter()
                .map(|target| news.subject(target))
                .collect();
            tabs.order(&panes[pane], &order);
        }
        Done::Focus { pane } => tabs.focus_pane(&panes[pane]),
        Done::ClosePane { pane } => tabs.close_pane(&panes[pane]),
    }
}

/// The original gives panes and groups random names. The last digits of sizes say nothing.
fn renamed(kept: &Value) -> Value {
    fn walk(value: &mut Value, names: &mut BTreeMap<String, String>) {
        for part in ["pane", "group"] {
            if let Some(Value::String(id)) = value[part].get_mut("id") {
                let next = format!("node {}", names.len());
                *id = names.entry(id.clone()).or_insert(next).clone();
            }
        }
        let sizes = value["group"].get_mut("sizes");
        for size in sizes.and_then(Value::as_array_mut).into_iter().flatten() {
            *size = json!((size.as_f64().unwrap() * 1e9).round());
        }
        for child in value["group"]["children"]
            .as_array_mut()
            .into_iter()
            .flatten()
        {
            walk(child, names);
        }
    }
    /// Some of the original's tabs keep the name of the one that they replaced.
    fn tab_names(value: &Value, names: &mut BTreeMap<String, String>) {
        for tab in value["pane"]["tabs"].as_array().into_iter().flatten() {
            let target = &tab["target"];
            let ids = ["agentId", "terminalId", "path"].map(|id| target[id].as_str());
            let own = tab["tabId"].as_str().unwrap();
            let name = ids.into_iter().flatten().next().map_or(own.into(), |id| {
                format!("{}_{id}", target["kind"].as_str().unwrap())
            });
            names.insert(own.into(), name);
        }
        let children = value["group"]["children"].as_array();
        for child in children.into_iter().flatten() {
            tab_names(child, names);
        }
    }
    let mut tabs = BTreeMap::new();
    tab_names(&kept["root"], &mut tabs);
    let mut text = kept.to_string();
    for (before, after) in tabs {
        text = text.replace(&format!("\"{before}\""), &format!("\"{after}\""));
    }
    let kept: Value = serde_json::from_str(&text).unwrap();
    let (mut kept, mut names) = (kept, BTreeMap::new());
    // They stay as they are.
    names.extend(["main", "explorer", "workspace-root"].map(|name| (name.into(), name.into())));
    walk(&mut kept["root"], &mut names);
    let focused = kept["focusedPaneId"].as_str().unwrap();
    kept["focusedPaneId"] = names[focused].clone().into();
    kept
}

fn stories() -> impl Iterator<Item = (usize, Story)> {
    let stories = include_str!("original-paned-tabs.jsonl").lines();
    stories
        .map(|story| serde_json::from_str(story).unwrap())
        .enumerate()
}

#[test]
fn tabs_are_in_the_same_panes_as_in_the_original() {
    for (at, story) in stories() {
        let (mut tabs, mut closed) = (Tabs::new(key()), Closed::new());
        let mut news = News::default();
        assert_eq!(news.seen(&tabs), story.begin);
        for (number, step) in story.steps.into_iter().enumerate() {
            let done = format!("{:?}", step.done);
            run(step.done, &mut tabs, &news, &mut closed);
            assert_eq!(
                news.seen(&tabs),
                step.seen,
                "story {at}, step {number}: {done}"
            );
        }
    }
}

#[test]
fn panes_are_kept_as_in_the_original() {
    for (at, story) in stories() {
        let mut layouts = Layouts::read(None);
        let (mut tabs, mut closed) = (layouts.tabs(&key()), Closed::new());
        let mut news = News::default();
        news.seen(&tabs);
        for step in story.steps {
            run(step.done, &mut tabs, &news, &mut closed);
            news.seen(&tabs);
        }
        if layouts.keep(&tabs, 0) {
            let all: Value = serde_json::from_str(&layouts.text()).unwrap();
            let kept = &all["state"]["layoutByWorkspace"]["host:here"];
            assert_eq!(renamed(kept), renamed(&story.kept), "story {at}");
        }
        let mut again = Layouts::read(Some(&layouts.text()));
        let own = again.tabs(&key());
        assert_eq!(News::default().seen(&own), story.restored, "story {at}");
        assert!(!again.keep(&own, 0), "story {at}");

        let theirs = json!({
            "state": { "layoutByWorkspace": { "host:here": story.kept } }, "version": 2,
        });
        let theirs = Layouts::read(Some(&theirs.to_string())).tabs(&key());
        assert_eq!(News::default().seen(&theirs), story.restored, "story {at}");
    }
}

#[test]
fn sizes_are_kept() {
    let mut layouts = Layouts::read(None);
    let mut tabs = layouts.tabs(&key());
    tabs.go_to(agent("a"));
    let main = tabs.paned().panes().focused().clone();
    tabs.split(&main, Side::Below);
    assert!(layouts.keep(&tabs, 0));
    let canvas = |tabs: &Tabs| tabs.paned().panes().canvas();
    let paseo_workspaces::Node::Group(group) = canvas(&tabs) else {
        panic!("there are two panes");
    };
    tabs.resize(group.id(), &[0.25, 0.75]);
    assert!(layouts.keep(&tabs, 0));
    let all: Value = serde_json::from_str(&layouts.text()).unwrap();
    let sizes = &all["state"]["splitSizesByWorkspace"]["host:here"];
    assert_eq!(sizes, &json!({ &group.id().0: [0.25, 0.75] }));
    let again = Layouts::read(Some(&layouts.text())).tabs(&key());
    assert_eq!(canvas(&again), canvas(&tabs));
}

#[test]
fn some_tabs_of_each_pane_stay_as_they_are() {
    let mut tabs = Tabs::new(key());
    let main = tabs.paned().panes().focused().clone();
    for id in ["a", "b", "c", "d"] {
        tabs.go_to(agent(id));
    }
    let side = tabs.split_with(&agent("d"), &main, Side::Right).unwrap();
    tabs.go_to(agent("e"));
    let alive = |tabs: &Tabs| {
        let mut alive: Vec<_> = tabs
            .open()
            .iter()
            .filter(|tab| tabs.alive().any(|own| own == *tab))
            .map(name)
            .collect();
        alive.sort();
        alive
    };
    // The tab that the user did not see for long does not come back by itself.
    assert_eq!(alive(&tabs), ["agent_b", "agent_c", "agent_d", "agent_e"]);
    assert_eq!(tabs.paned().selected_in(&main), Some(&agent("c")));
    tabs.close(&[agent("d"), agent("e")]);
    assert_eq!(tabs.paned().panes().focused(), &main);
    assert!(!tabs.paned().panes().open().contains(&&side));
}

#[test]
fn a_new_pane_is_not_taken_for_one_that_closed() {
    let mut tabs = Tabs::new(key());
    let main = tabs.paned().panes().focused().clone();
    tabs.go_to(agent("a"));
    tabs.go_to(agent("b"));
    let first = tabs.split_with(&agent("b"), &main, Side::Right).unwrap();
    let place = tabs.place_of(&agent("b")).unwrap();
    tabs.close(&[agent("b")]);
    let second = tabs.split(&main, Side::Right).unwrap();
    assert_ne!(first, second);
    tabs.focus_pane(&main);
    tabs.put_back(&agent("b"), &place);
    assert_eq!(tabs.paned().pane_of(&agent("b")), Some(&main));
}

/// `a` and `b` in the first pane and `c` in another one on its right, which has the focus.
fn beside() -> (Tabs, [PaneId; 2]) {
    let mut tabs = Tabs::new(key());
    for id in ["a", "b", "c"] {
        tabs.go_to(terminal(id));
    }
    let main = tabs.paned().panes().focused().clone();
    let right = tabs.split_with(&terminal("c"), &main, Side::Right);
    (tabs, [main, right.expect("there is room")])
}

fn terminal(id: &str) -> Subject {
    Subject::Terminal(id.into())
}

#[test]
fn a_dragged_tab_goes_where_the_user_lets_it_go() {
    let (mut tabs, [main, right]) = beside();
    let row = |tabs: &Tabs, pane: &PaneId| tabs.paned().row(pane).to_vec();
    let in_row = |pane: &PaneId, mark, index| TabDrop::InRow {
        pane: pane.clone(),
        place: Insertion { mark, index },
    };
    let on = |pane: &PaneId, place| TabDrop::On {
        pane: pane.clone(),
        place,
    };
    tabs.drop_tab(&terminal("a"), &in_row(&main, 2, 1));
    assert_eq!(row(&tabs, &main), [terminal("b"), terminal("a")]);
    assert_eq!(
        *tabs.paned().panes().focused(),
        right,
        "it only changes its place"
    );
    tabs.drop_tab(&terminal("a"), &in_row(&right, 0, 0));
    assert_eq!(row(&tabs, &right), [terminal("a"), terminal("c")]);
    assert_eq!(tabs.selected(), Some(&terminal("a")));

    let before = tabs.clone();
    tabs.drop_tab(&terminal("a"), &on(&right, DropPlace::Middle));
    tabs.drop_tab(&terminal("gone"), &on(&main, DropPlace::Middle));
    assert_eq!(tabs, before);
    tabs.drop_tab(&terminal("a"), &on(&main, DropPlace::Middle));
    assert_eq!(row(&tabs, &main), [terminal("b"), terminal("a")]);
    tabs.drop_tab(&terminal("b"), &on(&right, DropPlace::Beside(Side::Below)));
    let below = tabs.paned().panes().focused().clone();
    assert_eq!(row(&tabs, &below), [terminal("b")]);
    assert_eq!(tabs.paned().panes().open(), [&main, &right, &below]);
}

#[test]
fn keys_go_to_the_next_pane_or_take_the_tab_there() {
    let (mut tabs, [main, right]) = beside();
    assert!(!tabs.focus_beside(Side::Right));
    assert!(tabs.focus_beside(Side::Left));
    assert_eq!(*tabs.paned().panes().focused(), main);
    assert_eq!(tabs.selected(), Some(&terminal("b")));
    assert!(!tabs.move_beside(Side::Above));
    assert!(tabs.move_beside(Side::Right));
    assert_eq!(tabs.paned().row(&right), [terminal("c"), terminal("b")]);
    assert_eq!(tabs.selected(), Some(&terminal("b")));
    assert_eq!(*tabs.paned().panes().focused(), right);
}

#[test]
fn the_user_stays_where_they_are_when_a_tab_closes_by_itself() {
    let mut tabs = Tabs::new(key());
    let terminal = |id: &str| Subject::Terminal(id.into());
    tabs.go_to(agent("a"));
    let main = tabs.paned().panes().focused().clone();
    tabs.go_to_from(&agent("a"), terminal("gone"));
    tabs.split_with(&terminal("gone"), &main, Side::Right);
    tabs.go_to(agent("b"));
    let list = List {
        progress: Progress::Ready,
        terminals: vec![].into(),
    };
    tabs.move_to(&agent("b"), &main);
    // Its pane goes with it, and the user would be at the tab from which it was opened.
    tabs.follow_terminals(&list, &[]);
    assert!(!tabs.has(&terminal("gone")));
    assert_eq!(tabs.selected(), Some(&agent("b")));
}
