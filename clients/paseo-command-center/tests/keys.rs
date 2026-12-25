//! What the keys do in the command center. The original decides that in its screen, which cannot be
//! recorded without drawing it.

use std::rc::Rc;

use paseo_command_center::{
    App, Center, Did, Direction, Entry, Expected, Group, Key, List, Look, Metrics, Page, Row,
    ShowAll, Shown, Sublist, SublistName, Tab, Task, View, Workspace,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Sample;

impl App for Sample {
    type Key = &'static str;
    type Action = &'static str;
    type Icon = ();
}

fn entry(id: &str, task: Task<Sample>) -> Rc<Entry<Sample>> {
    Rc::new(Entry {
        id: id.into(),
        group: Group {
            rank: 0.into(),
            name: "actions".into(),
        },
        rank: 0.into(),
        keywords: vec![],
        shown: Shown::Always,
        look: Look::Action {
            section: None,
            title: id.into(),
            subtitle: None,
            value: None,
        },
        icon: None,
        task,
    })
}

/// "Settings", and "Theme" with two themes.
fn entries() -> Vec<Rc<Entry<Sample>>> {
    let themes = Rc::new(Sublist {
        name: SublistName::Themes,
        title: "Theme".into(),
        placeholder: String::new(),
        entries: vec![
            entry("Dark", Task::Run("dark")),
            entry("Light", Task::Run("light")),
        ],
    });
    vec![
        entry("Settings", Task::Run("settings")),
        entry("Theme", Task::Open(themes)),
    ]
}

fn workspace(key: &'static str) -> Rc<Workspace<Sample>> {
    Rc::new(Workspace {
        key,
        title: key.into(),
        subtitle: String::new(),
        change_request: Some(42),
        active_at: None,
        agents: vec![],
        background: false,
    })
}

struct Opened {
    center: Center<Sample>,
    entries: Vec<Rc<Entry<Sample>>>,
}

impl Opened {
    fn new(center: Center<Sample>) -> Self {
        let entries = entries();
        let mut opened = Self { center, entries };
        opened.show();
        opened
    }

    fn show(&mut self) {
        let typed = self.center.chooser.typed().to_owned();
        let archived = [workspace("old")];
        let page = self.center.page(&self.entries);
        let view = View {
            page,
            typed: &typed,
            workspaces: &[],
            visits: &[],
            open: None,
            shows_background: false,
            archived: &[],
            shows_all_archived_agents: self.center.shows_all_archived_agents(),
            latest_archived: &archived,
            entries: &self.entries,
            files: &[],
        };
        let list = List::new(view.sections(), &Metrics::new(14., false), Direction::Down);
        self.center.chooser.show(list, Expected::Nothing);
    }

    fn press(&mut self, key: Key) -> Did<Sample> {
        let did = self.center.press(key, Direction::Down);
        if matches!(did, Did::Turned(_)) {
            self.show();
        }
        did
    }

    fn type_text(&mut self, text: &str) {
        self.center.chooser.type_text(text);
        self.show();
    }

    fn is_in_sublist(&mut self) -> bool {
        matches!(self.center.page(&self.entries), Page::Sublist(_))
    }
}

fn takes(did: &Did<Sample>, action: &'static str) -> bool {
    matches!(did, Did::Takes(Row::Entry(entry)) if entry.task == Task::Run(action))
}

#[test]
fn tab_goes_around_and_backspace_goes_to_the_first_tab() {
    let mut opened = Opened::new(Tab::All.into());
    for tab in [Tab::Workspaces, Tab::Archived, Tab::Actions, Tab::All] {
        assert_eq!(opened.press(Key::Tab), Did::Turned(None));
        assert_eq!(opened.center.tab(), tab);
    }
    opened.press(Key::ShiftTab);
    assert_eq!(opened.center.tab(), Tab::Actions);
    opened.type_text("set");
    assert_eq!(opened.press(Key::Backspace), Did::Nothing);
    assert_eq!(opened.center.tab(), Tab::Actions);
    opened.type_text("");
    opened.press(Key::Backspace);
    assert_eq!(opened.center.tab(), Tab::All);
    assert_eq!(opened.press(Key::Backspace), Did::Nothing);
    assert_eq!(opened.press(Key::Escape), Did::Closes);
}

#[test]
fn a_list_of_its_own_opens_inside_and_escape_goes_back() {
    let mut opened = Opened::new(Tab::Actions.into());
    opened.type_text("theme");
    assert_eq!(opened.press(Key::Enter), Did::Turned(None));
    assert!(opened.is_in_sublist());
    assert_eq!(opened.center.chooser.typed(), "");
    assert_eq!(opened.press(Key::Tab), Did::Nothing);
    opened.press(Key::Down);
    assert!(takes(&opened.press(Key::Enter), "light"));
    assert_eq!(opened.press(Key::Escape), Did::Turned(None));
    assert!(!opened.is_in_sublist());
    assert_eq!(opened.center.tab(), Tab::Actions);
}

#[test]
fn escape_closes_a_list_that_a_key_opened_and_backspace_goes_back() {
    let mut opened = Opened::new(SublistName::Themes.into());
    assert!(opened.is_in_sublist());
    assert_eq!(opened.press(Key::Escape), Did::Closes);
    opened.press(Key::Backspace);
    assert!(!opened.is_in_sublist());
    assert_eq!(opened.center.tab(), Tab::All);
}

#[test]
fn a_list_that_nobody_offers_any_more_closes() {
    let mut opened = Opened::new(SublistName::Themes.into());
    opened.entries.truncate(1);
    opened.show();
    assert!(!opened.is_in_sublist());
    // The archived workspace, "Show all" and "Settings".
    assert_eq!(opened.center.chooser.list().rows().count(), 3);
}

#[test]
fn show_all_opens_the_archive_and_keeps_the_command_center() {
    let mut opened = Opened::new(Tab::All.into());
    opened.press(Key::Down);
    assert_eq!(opened.press(Key::Enter), Did::Turned(None));
    assert_eq!(opened.center.tab(), Tab::Archived);
    let did = opened.center.take(Row::ShowAll(ShowAll::Agents));
    assert_eq!(did, Did::Turned(None));
    assert!(opened.center.shows_all_archived_agents());
    assert!(!Center::<Sample>::from(Tab::Archived).shows_all_archived_agents());
}

#[test]
fn a_key_for_a_tab_keeps_what_was_typed() {
    let mut opened = Opened::new(Tab::All.into());
    opened.type_text("dark");
    opened.center.show_sublist(SublistName::Themes);
    opened.show();
    assert!(takes(&opened.press(Key::Enter), "dark"));
    opened.center.show_tab(Tab::Archived);
    opened.show();
    assert!(!opened.is_in_sublist());
    assert_eq!(opened.center.chooser.typed(), "dark");
}

#[test]
fn arrows_follow_the_list_when_it_goes_up() {
    let mut opened = Opened::new(SublistName::Themes.into());
    let up = |opened: &mut Opened, key| opened.center.press(key, Direction::Up);
    assert_eq!(up(&mut opened, Key::Up), Did::Marked(None));
    assert!(takes(&up(&mut opened, Key::Enter), "light"));
    up(&mut opened, Key::Down);
    assert!(takes(&up(&mut opened, Key::Enter), "dark"));
}

/// The original compares them in a circle: "a" fits better than "c", and the visits say the rest.
#[test]
fn many_workspaces_of_one_change_request_are_all_listed() {
    let title = |key: &'static str, title: &str| {
        Rc::new(Workspace {
            title: title.into(),
            ..(*workspace(key)).clone()
        })
    };
    let workspaces: Vec<_> = (0..90)
        .map(|index| match index % 3 {
            0 => title("a", "42"),
            1 => title("b", "none"),
            _ => title("c", "142"),
        })
        .collect();
    let view = View {
        page: Page::Tab(Tab::Workspaces),
        typed: "42",
        workspaces: &workspaces,
        visits: &["c", "b", "a"],
        open: None,
        shows_background: false,
        archived: &[],
        shows_all_archived_agents: false,
        latest_archived: &[],
        entries: &[],
        files: &[],
    };
    assert_eq!(view.sections()[0].rows.len(), 90);
}
