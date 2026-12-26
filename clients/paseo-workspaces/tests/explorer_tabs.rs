//! Compares tabs in the explorer and in the panes beside it with what the original app did.
//! `compare/record-explorer-tabs.mjs` recorded it.

use std::collections::BTreeMap;

use paseo_client::directory::Progress;
use paseo_client::terminals::{List, Terminal};
use paseo_workspaces::{
    HostId, Insertion, Layouts, OpensRequest, PaneId, Side, Subject, TabDrop, TabPlace, Tabs,
    WorkspaceKey,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Story {
    begin: Seen,
    steps: Vec<Step>,
    restored: Seen,
}

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    done: Done,
    seen: Seen,
}

/// Panes have their number in the order in which they are read. The explorer comes last.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Done {
    Go {
        target: Target,
    },
    GoFrom {
        target: Target,
        parent: Target,
    },
    GoIn {
        target: Target,
        pane: usize,
    },
    New {
        pane: usize,
    },
    /// The user wants to see it in the explorer.
    View {
        target: Target,
    },
    /// The user wants to see the pull request.
    Request {
        place: Place,
    },
    /// The branch has a pull request.
    Found {
        place: Place,
    },
    Toggle,
    Terminals {
        ids: Vec<String>,
    },
    Select {
        target: Target,
    },
    TakeOver {
        target: Target,
        by: Target,
    },
    Close {
        target: Target,
    },
    Reopen {
        target: Target,
    },
    ClosePane {
        pane: usize,
    },
    Move {
        target: Target,
        pane: usize,
    },
    /// The user drops it into a row.
    Drop {
        target: Target,
        pane: usize,
        index: usize,
    },
    SplitWith {
        target: Target,
        pane: usize,
    },
    Split {
        pane: usize,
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
    Setup,
    Files,
    ChangesTree,
    PullRequest,
    /// They have their number in the order in which they come.
    #[serde(rename = "new_tab")]
    New {
        number: usize,
    },
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Place {
    Explorer,
    Main,
    Side,
}

impl From<Place> for OpensRequest {
    fn from(place: Place) -> Self {
        match place {
            Place::Explorer => Self::Explorer,
            Place::Main => Self::Main,
            Place::Side => Self::Side,
        }
    }
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Seen {
    panes: Vec<SeenPane>,
    focused: usize,
    explorer: SeenPane,
    is_open: bool,
    parents: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq, Deserialize)]
struct SeenPane {
    tabs: Vec<String>,
    selected: Option<String>,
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
            Target::Setup => Subject::Setup(key().id),
            Target::Files => Subject::FILES,
            Target::ChangesTree => Subject::CHANGES_TREE,
            Target::PullRequest => Subject::PULL_REQUEST,
            Target::New { number } => self.0[number].clone(),
        }
    }

    fn name(&mut self, subject: &Subject) -> String {
        match subject {
            Subject::Agent(id) => format!("agent_{id}"),
            Subject::Terminal(id) => format!("terminal_{id}"),
            Subject::File(path) => format!("file_{path}"),
            Subject::Setup(_) => "setup".into(),
            Subject::View(view) => view.kind().into(),
            Subject::New(_) => {
                let known = self.0.iter().position(|own| own == subject);
                let number = known.unwrap_or_else(|| {
                    self.0.push(subject.clone());
                    self.0.len() - 1
                });
                format!("new_tab_{number}")
            }
            other => unreachable!("no story has {other:?}"),
        }
    }

    fn seen(&mut self, tabs: &Tabs) -> Seen {
        let paned = tabs.paned();
        let focused = paned.panes().focused();
        let focused = paned.panes().open().iter().position(|own| *own == focused);
        let pane = |pane: PaneId| SeenPane {
            tabs: paned.row(&pane).iter().map(|tab| self.name(tab)).collect(),
            selected: paned.selected_in(&pane).map(|tab| self.name(tab)),
        };
        let mut panes: Vec<_> = panes(tabs).into_iter().map(pane).collect();
        let parents = (paned.all()).filter_map(|own| Some((own, paned.parent_of(own)?)));
        Seen {
            explorer: panes.pop().unwrap(),
            panes,
            focused: focused.unwrap(),
            is_open: tabs.explorer().is_open,
            parents: parents
                .map(|(own, parent)| (self.name(own), self.name(parent)))
                .collect(),
        }
    }
}

fn panes(tabs: &Tabs) -> Vec<PaneId> {
    let panes = tabs.paned().panes();
    let open = panes.open().into_iter();
    open.chain(panes.docked()).cloned().collect()
}

fn key() -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("host".into()),
        id: "here".into(),
    }
}

fn terminals(ids: Vec<String>) -> List {
    let terminal = |id: String| Terminal {
        name: id.clone(),
        id,
        title: None,
        mark: None,
    };
    List {
        progress: Progress::Ready,
        terminals: ids.into_iter().map(terminal).collect(),
    }
}

type Closed = BTreeMap<Subject, TabPlace>;

fn run(done: Done, tabs: &mut Tabs, news: &News, closed: &mut Closed) {
    let panes = panes(tabs);
    match done {
        Done::Go { target } => tabs.go_to(news.subject(target)),
        Done::GoFrom { target, parent } => {
            tabs.go_to_from(&news.subject(parent), news.subject(target));
        }
        Done::GoIn { target, pane } => tabs.go_to_in(&panes[pane], &news.subject(target)),
        Done::New { pane } => {
            tabs.go_to_new_tab(&panes[pane]);
        }
        Done::View { target } => {
            tabs.open_explorer(true);
            tabs.go_to_in_explorer(&news.subject(target));
        }
        Done::Request { place } => tabs.go_to_request(place.into()),
        Done::Found { place } => {
            tabs.found_request(place.into());
        }
        Done::Toggle => tabs.open_explorer(!tabs.explorer().is_open),
        Done::Terminals { ids } => tabs.follow_terminals(&terminals(ids), &[]),
        Done::Select { target } => tabs.select(&news.subject(target)),
        Done::TakeOver { target, by } => tabs.replace(&news.subject(target), &news.subject(by)),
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
        Done::ClosePane { pane } => tabs.close_pane(&panes[pane]),
        Done::Move { target, pane } => tabs.move_to(&news.subject(target), &panes[pane]),
        Done::Drop {
            target,
            pane,
            index,
        } => tabs.drop_tab(
            &news.subject(target),
            &TabDrop::InRow {
                pane: panes[pane].clone(),
                place: Insertion { index, mark: 0 },
            },
        ),
        Done::SplitWith { target, pane } => {
            tabs.split_with(&news.subject(target), &panes[pane], Side::Right);
        }
        Done::Split { pane } => {
            tabs.split(&panes[pane], Side::Below);
        }
    }
    if tabs.take_way_to_explorer() {
        tabs.open_explorer(true);
    }
}

#[test]
fn tabs_are_in_the_explorer_as_in_the_original() {
    let stories = include_str!("original-explorer-tabs.jsonl").lines();
    for (at, story) in stories.enumerate() {
        let story: Story = serde_json::from_str(story).unwrap();
        let mut layouts = Layouts::read(None);
        let (mut tabs, mut closed) = (layouts.tabs(&key()), Closed::new());
        let mut news = News::default();
        assert_eq!(news.seen(&tabs), story.begin);
        for (number, step) in story.steps.into_iter().enumerate() {
            let done = format!("{:?}", step.done);
            run(step.done, &mut tabs, &news, &mut closed);
            let seen = news.seen(&tabs);
            assert_eq!(seen, step.seen, "story {at}, step {number}: {done}");
        }
        layouts.keep(&tabs, 0);
        let again = Layouts::read(Some(&layouts.text())).tabs(&key());
        let seen = News::default().seen(&again);
        assert_eq!(seen, story.restored, "story {at}, kept");
    }
}

#[test]
fn the_only_pane_stays_without_its_last_tab() {
    let mut tabs = Tabs::new(key());
    tabs.go_to_request(OpensRequest::Main);
    tabs.open_explorer(true);
    tabs.go_to_in_explorer(&Subject::PULL_REQUEST);
    let docked = tabs.paned().panes().docked();
    assert_eq!(tabs.paned().pane_of(&Subject::PULL_REQUEST), docked);
    assert!(matches!(tabs.selected(), Some(Subject::New(_))));
}

#[test]
fn the_explorer_closes_when_it_gives_its_last_tab_away() {
    let mut tabs = Tabs::new(key());
    tabs.open_explorer(true);
    let docked = tabs.paned().panes().docked().cloned().unwrap();
    let [main] = &panes(&tabs)[..1] else {
        unreachable!("there is always a pane");
    };
    let terminal = Subject::Terminal("x".into());
    tabs.go_to_in(&docked, &terminal);
    tabs.close(&[Subject::FILES, Subject::CHANGES_TREE]);
    assert!(tabs.explorer().is_open);
    tabs.go_to_in(main, &terminal);
    assert_eq!(tabs.paned().pane_of(&terminal), Some(main));
    assert!(!tabs.explorer().is_open);
    assert!(matches!(tabs.paned().row(&docked), [Subject::New(_)]));
}
