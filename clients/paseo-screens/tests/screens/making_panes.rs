//! Making, leaving and closing panes, and the pages of new tabs in them.

use std::rc::Rc;

use gpui::{Pixels, Point, point, px};
use paseo_client::directory::{Shown, Workspaces};
use paseo_command_center_contents::Can;
use paseo_command_center_view::names as center;
use paseo_new_tab_view::names as new_tab;
use paseo_screens::Told;
use paseo_shortcuts::Action;
use paseo_terminal::profiles::Profile;
use paseo_ui::names::Name;
use paseo_ui::question;
use paseo_ui::shell;
use paseo_workspaces::{ExplorerView, Launch, Subject};
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

use super::panes::{kept, left, right, tab};
use super::{App, WIDE, agent, agent_tab, directory, from, row, terminal, with_terminals};

/// Workspace "one" with these terminals in two panes.
fn beside(main: &[&str], other: &[&str]) -> App {
    let tabs = |ids: &[&str]| -> Vec<Value> { ids.iter().map(|id| tab("terminal", id)).collect() };
    let mut app = App::open_again(WIDE, &kept(&tabs(main), &tabs(other)));
    app.tell(vec![]);
    app.driver.click(&row("one"));
    app.list("one", &[main, other].concat());
    app.look_away();
    app.asked.take();
    app
}

fn new(number: u64) -> Name {
    list::tab(&Subject::New(number))
}

impl App {
    /// Keys do this only on a Mac.
    pub(super) fn act(&mut self, action: Action) {
        let did = self
            .driver
            .update(|window, cx| paseo_ui::shortcuts::run(action, window, cx));
        assert!(did, "{action:?}");
        self.settle();
    }

    fn middle(&mut self, name: &Name) -> Point<Pixels> {
        self.place(name).center()
    }

    /// Whether a tab is in this pane.
    pub fn is_in(&mut self, pane: &Name, tab: &Name) -> bool {
        let tab = self.middle(tab);
        self.place(pane).contains(&tab)
    }

    fn asks(&mut self) -> Option<String> {
        self.driver.heard(&question::QUESTION)?.label
    }
}

/// The workspaces, with more said of each.
fn with(more: impl Fn(&mut Value)) -> Shown {
    let mut shown = directory(vec![]);
    let all = std::mem::take(&mut shown.workspaces);
    let own = all.iter().map(|own| {
        let mut said = serde_json::to_value(own).expect("it can be written");
        more(&mut said);
        from(said)
    });
    shown.workspaces = Workspaces::new(all.projects().cloned(), own.collect::<Vec<_>>());
    shown
}

fn told() -> Told {
    Told {
        archive: Can::of(|_| true),
        ..App::told(vec![], true)
    }
}

#[test]
fn a_workspace_without_tabs_has_a_new_one_once_that_is_known() {
    let mut app = App::open(WIDE);
    app.tell(vec![]);
    app.driver.click(&row("one"));
    app.look_away();
    assert!(!app.is_there(&new_tab::PAGE));
    assert!(!app.is_there(&new(1)));
    app.list("one", &[]);
    app.settle();
    assert!(app.is_there(&new(1)));
    let first = new_tab::launch(Launch::Agent);
    assert!(app.driver.has_focus(&first));
    // Nothing is left to close.
    app.act(Action::ClosePane);
    assert!(app.is_there(&new(1)));
}

#[test]
fn what_the_user_chooses_takes_the_place_of_a_new_tab() {
    let mut app = with_terminals(&["t"]);
    app.look_away();
    app.act(Action::NewTab);
    assert!(app.is_there(&new_tab::PAGE));
    app.driver.click(&new_tab::launch(Launch::Agent));
    app.settle();
    assert!(!app.is_there(&new_tab::PAGE));
    assert!(!app.is_there(&new(2)));

    // The keys for a terminal make this tab one, and not another.
    app.act(Action::NewTab);
    let place = app.middle(&new(3)).x;
    app.act(Action::NewTerminal);
    assert!(app.is_there(&terminal("new")));
    assert!(!app.is_there(&new(3)));
    assert!((app.middle(&terminal("new")).x - place).abs() < px(40.));
}

#[test]
fn a_pane_splits_and_the_new_one_has_the_keyboard() {
    let mut app = with_terminals(&["t"]);
    app.look_away();
    app.driver.click(&list::SPLIT_MENU_BUTTON);
    app.driver.click(&list::SPLIT_RIGHT);
    app.settle();
    assert!(app.place(&new_tab::PAGE).left() > app.middle(&terminal("t")).x);
    assert!(app.driver.has_focus(&new_tab::launch(Launch::Agent)));
    app.driver.press("down");
    app.driver.press("enter");
    app.settle();
    assert!(app.asked.take().iter().any(|told| told.contains("create")));
    let (one, other) = (app.middle(&terminal("t")), app.middle(&terminal("new")));
    assert!(other.x > one.x + px(200.), "{one:?} {other:?}");

    app.act(Action::SplitDown);
    assert!(app.place(&new_tab::PAGE).top() > other.y + px(200.));
}

#[test]
fn keys_go_from_pane_to_pane_and_take_tabs_along() {
    let mut app = beside(&["t", "u"], &["v"]);
    app.act(Action::FocusRight);
    app.act(Action::MoveTabLeft);
    // It was the only one there.
    assert!(!app.is_there(&right()));
    app.act(Action::SplitRight);
    app.act(Action::FocusLeft);
    app.act(Action::MoveTabRight);
    assert!(app.is_in(&left(), &terminal("t")));
    assert!(!app.is_in(&left(), &terminal("v")));
    // The user went along.
    app.act(Action::NewTab);
    let page = app.place(&new_tab::PAGE).center();
    assert!(!app.place(&left()).contains(&page));
}

#[test]
fn a_tab_is_dragged_to_another_pane() {
    let mut app = beside(&["t", "u"], &["v"]);
    let (from, to) = (app.middle(&terminal("u")), app.middle(&right()));
    app.driver.carry(from, to);
    app.driver.let_go(to);
    app.settle();
    assert!(app.is_in(&right(), &terminal("u")));
    assert!(app.is_in(&left(), &terminal("t")));

    // Near an edge, it gets a pane of its own.
    let place = app.place(&right());
    let edge = point(place.center().x, place.bottom() - px(10.));
    let from = app.middle(&terminal("u"));
    app.driver.carry(from, edge);
    app.driver.let_go(edge);
    app.settle();
    let (above, below) = (app.middle(&terminal("v")), app.middle(&terminal("u")));
    assert!(below.y > above.y + px(200.));
}

#[test]
fn a_pane_closes_with_all_its_tabs_after_one_question() {
    let mut app = beside(&["t"], &["u", "v"]);
    app.act(Action::FocusRight);
    app.asked.take();
    app.act(Action::ClosePane);
    let asked = app.asks().unwrap_or_default();
    assert!(asked.contains("Close pane?"), "{asked}");
    app.driver.click(&question::NO);
    app.settle();
    assert!(app.is_there(&right()));

    app.act(Action::ClosePane);
    app.driver.click(&question::YES);
    app.settle();
    assert!(!app.is_there(&right()) && app.is_there(&terminal("t")));
    let told = app.asked.take();
    assert!(told.iter().any(|told| told == "close all u v"), "{told:?}");

    // The last one stays.
    app.act(Action::ClosePane);
    assert_eq!(app.asks(), None);
    assert!(app.is_there(&terminal("t")));
}

#[test]
fn archived_agents_open_from_the_menus_and_from_a_new_tab() {
    let mut app = App::open(WIDE);
    app.follow(told());
    app.driver.click(&row("one"));
    app.list("one", &[]);
    app.look_away();
    app.settle();
    app.driver.click(&new_tab::archived_agent("gone"));
    app.settle();
    assert!(app.is_there(&agent_tab("gone")));
    assert!(!app.is_there(&new_tab::PAGE));

    app.driver.click(&list::HEADER_MENU_BUTTON);
    app.driver.click(&list::ARCHIVED_AGENTS);
    app.settle();
    app.driver.click(&list::ALL_ARCHIVED);
    app.settle();
    assert!(app.is_there(&center::PANEL));
}

#[test]
fn a_session_is_imported_into_the_open_workspace() {
    let mut app = App::open(WIDE);
    app.follow(Told {
        directory: with(|said| said["workspaceDirectory"] = json!("/one")),
        ..told()
    });
    app.driver.click(&row("one"));
    app.look_away();
    app.driver.click(&list::HEADER_MENU_BUTTON);
    app.driver.click(&list::HEADER_IMPORT);
    app.settle();
    let told = app.asked.take();
    let wanted = format!("providers {:?}", Some(Some("/one")));
    assert!(told.contains(&wanted), "{told:?}");
}

#[test]
fn changed_lines_lead_to_the_changes() {
    let mut app = App::open(WIDE);
    let mut directory = with(|said| said["diffStat"] = json!({ "additions": 3, "deletions": 1 }));
    directory.agents = super::directory(vec![agent("a", "one", &json!({}))]).agents;
    app.follow(Told {
        directory,
        ..told()
    });
    app.driver.click(&row("one"));
    app.look_away();
    app.load_all(&["a"]);
    app.settle();
    app.driver.click(&list::CHANGED_LINES);
    app.settle();
    assert!(app.is_there(&list::explorer_tab(ExplorerView::Changes)));
    assert!(!app.is_there(&list::tab(&Subject::CHANGES)));
    app.driver.click(&list::CHANGED_LINES);
    app.settle();
    assert!(app.is_there(&list::tab(&Subject::CHANGES)));
}

#[test]
fn a_new_tab_leads_to_the_terminal_profiles() {
    let asked = Rc::new(std::cell::Cell::new(false));
    let mut app = with_terminals(&["t"]);
    let own = asked.clone();
    app.driver.update(|window, cx| {
        let shell = window.root::<shell::Shell>().flatten().expect("it is open");
        cx.subscribe(&shell, move |_, event: &shell::Asked, _| {
            own.set(own.get() || *event == shell::Asked::TerminalProfiles);
        })
        .detach();
    });
    app.follow(Told {
        profiles: Profile::all(Some(&[from(
            json!({ "id": "p", "name": "Top", "command": "top" }),
        )])),
        ..told()
    });
    app.look_away();
    app.act(Action::NewTab);
    app.driver.click(&new_tab::EDIT_PROFILES);
    app.settle();
    assert!(asked.get());
}
