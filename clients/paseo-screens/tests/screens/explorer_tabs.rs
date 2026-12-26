//! The explorer takes the same tabs as the panes.

use std::rc::Rc;
use std::time::Duration;

use gpui::{MouseButton, point, px};
use paseo_new_tab_view::names as new_tab;
use paseo_screens::{Beside, Reading};
use paseo_ui::names::{self as shell, Name};
use paseo_workspaces::{ExplorerView, Launch, OpensRequest, Subject};
use paseo_workspaces_view::names as list;

use super::explorer::{explorer_tab, in_git, is_beside};
use super::panes::left;
use super::request::merge_request;
use super::{App, Memory, PHONE, WIDE, row, terminal, typed};

const FILES: ExplorerView = ExplorerView::Files;

/// Workspace "one" with these terminals and its explorer.
fn opened(kept: &Rc<Memory>, terminals: &[&str]) -> App {
    let mut app = App::open_again(WIDE, kept);
    app.tell_files(vec![], true);
    app.driver.click(&row("one"));
    app.list("one", terminals);
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.look_away();
    app.asked.take();
    app
}

impl App {
    fn come_to_rest(&mut self) {
        self.driver.wait(Duration::from_millis(500));
    }

    fn is_in_explorer(&mut self, tab: &Name) -> bool {
        let tab = self.place(tab).center();
        self.place(&list::EXPLORER_TABS).contains(&tab)
    }

    pub fn drag_tab(&mut self, tab: &Name, to: &Name) {
        let from = self.place(tab).center();
        let to = self.place(to);
        // Behind all its tabs.
        let to = point(to.right() - px(60.), to.center().y);
        self.driver.carry(from, to);
        self.driver.let_go(to);
        self.come_to_rest();
    }

    fn close_with_mouse(&mut self, tab: &Name) {
        self.driver.click_with(MouseButton::Middle, tab);
        self.come_to_rest();
    }

    /// There is one, and the user wants it there.
    fn find_request(&mut self, place: OpensRequest) {
        let reading = Reading {
            beside: Beside {
                pull_request: place,
                ..Beside::default()
            },
            ..Reading::default()
        };
        self.driver.update(|_, cx| reading.set(cx));
        self.show_checkout(in_git());
        self.show_checkout(merge_request(7, "success"));
        self.come_to_rest();
    }

    fn open_in_explorer(&mut self, launch: Launch) {
        self.driver.click(&list::EXPLORER_NEW_TAB);
        self.driver.click(&list::new_tab(launch));
        self.come_to_rest();
    }
}

#[test]
fn its_button_opens_new_tabs_there() {
    let mut app = opened(&Rc::default(), &["t"]);
    app.show_checkout(in_git());
    app.open_in_explorer(Launch::Terminal);
    assert!(app.is_in_explorer(&terminal("new")));
    assert!(!app.is_in_explorer(&terminal("t")));
    assert!(app.asked.take().iter().any(|told| told.contains("create")));

    app.open_in_explorer(Launch::Diff);
    assert!(app.is_in_explorer(&list::tab(&Subject::CHANGES)));
    // It is there already.
    app.driver.click(&list::EXPLORER_NEW_TAB);
    assert!(!app.is_there(&list::new_tab(Launch::Files)));
}

#[test]
fn a_tab_goes_there_and_back() {
    let mut app = opened(&Rc::default(), &["t", "u"]);
    app.drag_tab(&terminal("u"), &list::EXPLORER_TABS);
    assert!(app.is_in_explorer(&terminal("u")));
    assert!(!app.is_in_explorer(&terminal("t")));
    let attached = app.attached();
    assert!(attached.contains(&"t".into()) && attached.contains(&"u".into()));

    let row = list::tab(&Subject::Terminal("t".into()));
    app.drag_tab(&terminal("u"), &row);
    assert!(!app.is_in_explorer(&terminal("u")));
    // The files have no place elsewhere.
    app.drag_tab(&explorer_tab(FILES), &row);
    assert!(app.is_in_explorer(&explorer_tab(FILES)));
}

#[test]
fn a_terminal_that_comes_there_gets_the_keyboard() {
    // The one that comes to see in the pane at the same time is before it, then behind it.
    for (moved, stays) in [("u", "t"), ("t", "u")] {
        let mut app = opened(&Rc::default(), &["t", "u"]);
        app.driver.click(&terminal(moved));
        app.drag_tab(&terminal(moved), &list::EXPLORER_TABS);
        app.driver.type_text("a");
        assert_eq!(typed(&app), [format!("type {moved} a")]);
        // Only once.
        let pane = app.place(&left()).center();
        app.driver.click_at(pane);
        app.come_to_rest();
        app.driver.type_text("b");
        assert_eq!(typed(&app), [format!("type {stays} b")]);
    }
}

#[test]
fn its_tabs_are_there_again_after_a_restart() {
    let kept = Rc::default();
    let mut app = opened(&kept, &["t", "u"]);
    app.drag_tab(&terminal("u"), &list::EXPLORER_TABS);
    drop(app);

    let mut app = App::open_again(WIDE, &kept);
    app.tell_files(vec![], true);
    app.list("one", &["t", "u"]);
    app.come_to_rest();
    assert!(is_beside(&mut app));
    assert!(app.is_in_explorer(&terminal("u")));
    assert!(!app.is_in_explorer(&terminal("t")));
}

#[test]
fn a_pane_and_the_explorer_stay_when_their_last_tab_is_dragged_away() {
    let mut app = opened(&Rc::default(), &["t"]);
    app.show_checkout(in_git());
    app.drag_tab(&terminal("t"), &list::EXPLORER_TABS);
    assert!(app.is_there(&new_tab::PAGE));
    for view in [FILES, ExplorerView::Changes] {
        app.close_with_mouse(&explorer_tab(view));
    }
    app.drag_tab(&terminal("t"), &list::tab(&Subject::New(2)));
    assert!(!app.is_in_explorer(&terminal("t")));
    assert!(is_beside(&mut app));
    assert!(app.is_there(&new_tab::PAGE));
}

/// A fault of the original. What shows in place of the panes can't become anything.
#[test]
fn no_pane_is_left_after_the_pull_request_was_its_last_tab() {
    let kept = Rc::default();
    let mut app = opened(&kept, &[]);
    let tab = explorer_tab(ExplorerView::PullRequest);
    app.find_request(OpensRequest::Main);
    assert!(!app.is_in_explorer(&tab));
    app.open_in_explorer(Launch::PullRequest);
    assert!(app.is_in_explorer(&tab));
    app.driver.click(&new_tab::launch(Launch::Agent));
    app.come_to_rest();
    assert!(app.is_there(&new_tab::PAGE));
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.come_to_rest();
    assert!(is_beside(&mut app), "nothing else is left");
    drop(app);

    let mut app = App::open_again(WIDE, &kept);
    app.tell_files(vec![], true);
    app.list("one", &[]);
    app.come_to_rest();
    app.driver.click(&new_tab::launch(Launch::Agent));
    app.come_to_rest();
    assert!(!app.is_there(&new_tab::PAGE));
}

/// A fault of the original.
#[test]
fn the_explorer_goes_with_the_pull_request_as_its_last_tab() {
    let mut app = opened(&Rc::default(), &["t"]);
    let tab = explorer_tab(ExplorerView::PullRequest);
    app.find_request(OpensRequest::Explorer);
    for view in [FILES, ExplorerView::Changes] {
        app.close_with_mouse(&explorer_tab(view));
    }
    assert!(app.is_in_explorer(&tab));
    app.driver.click(&list::NEW_TAB);
    app.driver.click(&list::new_tab(Launch::PullRequest));
    app.come_to_rest();
    assert!(!is_beside(&mut app));
    assert!(app.is_there(&tab));
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.come_to_rest();
    assert!(app.is_there(&new_tab::PAGE));
    assert!(!app.is_there(&explorer_tab(FILES)));
}

#[test]
fn a_new_tab_there_offers_what_only_the_explorer_shows() {
    let mut app = opened(&Rc::default(), &["t"]);
    app.show_checkout(in_git());
    // A press in the middle closes one like all other tabs.
    for view in [FILES, ExplorerView::Changes] {
        app.close_with_mouse(&explorer_tab(view));
    }
    // It closed with the last one.
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.come_to_rest();
    let page = new_tab::launch(Launch::Files);
    assert!(app.is_there(&page));
    app.driver.click(&page);
    app.come_to_rest();
    assert!(app.is_in_explorer(&explorer_tab(FILES)));
    assert!(!app.is_there(&new_tab::PAGE));
}

#[test]
fn a_pull_request_gets_its_tab_where_the_user_wants_it() {
    let tab = explorer_tab(ExplorerView::PullRequest);
    for (place, is_beside) in [
        (OpensRequest::Explorer, true),
        (OpensRequest::Main, false),
        (OpensRequest::Side, false),
    ] {
        let mut app = opened(&Rc::default(), &["t"]);
        app.find_request(place);
        assert_eq!(app.is_in_explorer(&tab), is_beside, "{place:?}");
        let is_main = app.place(&left()).contains(&app.place(&tab).center());
        assert_eq!(is_main, place == OpensRequest::Main);
        // The user stays where they are.
        assert!(app.attached().contains(&"t".into()));

        // It comes by itself only once.
        app.close_with_mouse(&tab);
        app.show_checkout(merge_request(7, "failed"));
        app.come_to_rest();
        assert!(!app.is_there(&tab));
    }
}

#[test]
fn on_a_phone_a_tab_there_covers_the_others() {
    let mut app = super::explorer::beside(PHONE);
    app.list("one", &["t"]);
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.come_to_rest();
    app.open_in_explorer(Launch::Terminal);
    assert!(app.is_in_explorer(&terminal("new")));
    app.asked.take();
    app.driver.click(&explorer_tab(FILES));
    app.come_to_rest();
    assert!(app.is_there(&terminal("new")));
}
