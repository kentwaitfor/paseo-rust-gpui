//! What the command center does with panes.

use paseo_new_tab_view::names as new_tab;
use paseo_ui::names as shell;
use paseo_workspaces::ExplorerView;

use super::center::{entry, with};
use super::explorer::{beside, explorer_tab, in_git};
use super::panes::{kept, left, right, tab};
use super::{App, PHONE, WIDE, row, terminal};

/// "t" is in the pane at the left, which has the focus, and "u" in the other one.
fn in_two_panes() -> App {
    let kept = kept(&[tab("terminal", "t")], &[tab("terminal", "u")]);
    let mut app = App::open_again(WIDE, &kept);
    app.tell_files(vec![], true);
    app.driver.click(&row("one"));
    app.list("one", &["t", "u"]);
    app.show_checkout(in_git());
    app.settle();
    app
}

impl App {
    fn is_listed(&mut self, text: &str, id: &str) -> bool {
        // The program in the terminal gets most keys.
        if self.is_there(&shell::SIDEBAR_SEARCH) {
            self.driver.click(&shell::SIDEBAR_SEARCH);
        } else {
            with(&mut self.driver, "k");
        }
        self.driver.type_text(text);
        self.settle();
        self.is_there(&entry(id))
    }

    fn take_listed(&mut self, text: &str, id: &str) {
        assert!(self.is_listed(text, id), "{id}");
        self.driver.click(&entry(id));
        self.settle();
    }
}

#[test]
fn it_moves_the_tab_and_splits_the_pane() {
    let mut app = in_two_panes();
    assert!(app.is_in(&left(), &terminal("t")));
    app.take_listed("move tab right", "workspace:pane:move-tab-right");
    assert!(app.is_in(&right(), &terminal("t")));

    let mut app = in_two_panes();
    app.take_listed("focus pane right", "workspace:pane:focus-right");
    app.take_listed("split pane down", "workspace:pane:split-down");
    assert!(app.is_there(&new_tab::PAGE));
    assert!(app.is_in(&right(), &terminal("u")));
}

#[test]
fn it_opens_the_pull_request_in_the_pane_that_the_user_chooses() {
    let request = explorer_tab(ExplorerView::PullRequest);
    for (is_beside, id) in [(false, "focused-pane"), (true, "side-pane")] {
        let mut app = in_two_panes();
        let id = format!("workspace:tab:open:pull-request:{id}");
        app.take_listed("open pull request in", &id);
        assert!(app.is_there(&request));
        assert_eq!(app.is_in(&left(), &request), !is_beside, "{id}");
        // The pane at the side is one of its own.
        assert!(!app.is_in(&right(), &request));
    }
}

#[test]
fn a_phone_has_no_commands_for_panes() {
    let mut app = beside(PHONE);
    app.show_checkout(in_git());
    assert!(!app.is_listed("split pane down", "workspace:pane:split-down"));
}
