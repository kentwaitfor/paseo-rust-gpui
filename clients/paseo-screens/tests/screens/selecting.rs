//! Picking out several workspaces, and archiving them together.

use gpui::Modifiers;
use paseo_client::workspaces::Archived;
use paseo_protocol::WorkspaceArchiveWarning;
use paseo_screens::names;
use paseo_ui::question;
use paseo_ui::shortcut::Keyboard;
use paseo_workspaces_view::names as list;

use super::{
    App, WIDE, agents, changing::key, directory_with, row, workspace_archives::ARCHIVE,
    workspace_archives::loss,
};

const ALL: [&str; 4] = ["four", "one", "three", "two"];

impl App {
    /// Four workspaces, from top to bottom as in [`ALL`], of which the user has opened the last one.
    fn open_to_select(losses: &[WorkspaceArchiveWarning]) -> Self {
        let mut app = Self::open(WIDE);
        app.asked.losses.replace(Some(losses.to_vec()));
        app.tell_able(agents());
        app.tell_all_of(directory_with(agents(), &ALL));
        app.driver.click(&row("two"));
        app.settle();
        app.asked.take();
        app
    }

    fn click_with(&mut self, workspace: &str, keys: Modifiers) {
        self.driver.click_holding(&row(workspace), keys);
        self.settle();
    }

    /// Those with a mark, or `None` if nothing can be picked.
    fn picked(&mut self) -> Option<Vec<&'static str>> {
        self.is_there(&names::SELECTION).then(|| {
            let is_picked = |id: &&str| {
                let heard = self.driver.heard(&row(id)).unwrap();
                assert_eq!(heard.role, "CheckBox");
                heard.toggled.as_deref() == Some("True")
            };
            ALL.into_iter().filter(is_picked).collect()
        })
    }
}

/// Cmd on a Mac, and Ctrl elsewhere.
fn command() -> Modifiers {
    match Keyboard::NATIVE {
        Keyboard::Mac => Modifiers::command(),
        Keyboard::Other => Modifiers::control(),
    }
}

#[test]
fn presses_pick_workspaces_out_one_by_one_or_many_at_once() {
    let mut app = App::open_to_select(&[]);
    app.click_with("one", command());
    app.click_with(
        "three",
        Modifiers {
            shift: true,
            ..command()
        },
    );
    assert_eq!(app.picked(), None);
    app.asked.take();

    let shift = Modifiers::shift();
    app.click_with("one", shift);
    assert_eq!(app.picked().unwrap(), ["one"]);
    app.click_with("two", shift);
    assert_eq!(app.picked().unwrap(), ["one", "three", "two"]);
    app.click_with("three", shift);
    assert_eq!(app.picked().unwrap(), ["one", "three"]);
    app.click_with("four", shift);
    assert_eq!(app.picked().unwrap(), ["four", "one"]);
    app.click_with("two", command());
    app.click_with("one", Modifiers::default());
    assert_eq!(app.picked().unwrap(), ["four", "two"]);
    assert!(app.asked.take().is_empty(), "nothing is opened");

    // Neither the menus of the rows nor their cards are there meanwhile.
    app.driver.hover(&row("one"));
    app.settle();
    assert!(!app.is_there(&list::kebab(&key("one"))));
    assert!(!app.is_there(&list::CARD));
    app.driver.click(&names::SELECTION_EXIT);
    app.settle();
    assert_eq!(app.picked(), None);
}

#[test]
fn escape_and_a_closed_sidebar_end_the_picking() {
    let mut app = App::open_to_select(&[]);
    app.choose("one", "select");
    assert_eq!(app.picked().unwrap(), ["one"]);
    app.driver.press("escape");
    app.settle();
    assert_eq!(app.picked(), None);
    assert!(app.asked.take().is_empty(), "no agent is stopped");

    app.choose("one", "select");
    let toggle = match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-b",
        Keyboard::Other => "ctrl-b",
    };
    app.driver.press(toggle);
    app.settle();
    app.driver.press(toggle);
    app.settle();
    assert_eq!(app.picked(), None);
}

#[test]
fn what_is_gone_is_not_picked_any_more() {
    let mut app = App::open_to_select(&[]);
    app.choose("one", "select");
    app.click_with("three", Modifiers::default());
    app.tell_all_of(directory_with(agents(), &["one", "two"]));
    app.settle();
    let count = app.driver.heard(&names::SELECTION).unwrap().label;
    assert_eq!(count.as_deref(), Some("1 selected"));

    // The keys are for what is picked, also if that is nothing.
    app.click_with("one", Modifiers::default());
    app.driver.press(ARCHIVE);
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    assert!(app.archived().is_empty());
    assert!(app.is_there(&names::SELECTION));
}

#[test]
fn all_that_is_picked_is_archived_and_comes_back_together() {
    let mut app = App::open_to_select(&[]);
    app.choose("one", "select");
    app.click_with("three", Modifiers::default());
    app.driver.press(ARCHIVE);
    app.settle();
    let asked = ["inspect one three", "archive one", "archive three"];
    assert_eq!(app.archived(), asked);
    assert_eq!(app.picked(), None);
    let text = "2 workspaces archived";
    assert_eq!(app.message().as_deref(), Some(text));
    app.driver.click(&names::UNDO_WORKSPACE_ARCHIVE);
    app.settle();
    assert_eq!(app.archived(), ["undo one", "undo three"]);
    assert_eq!(app.message(), None);
}

#[test]
fn the_user_is_asked_once_about_all_of_them() {
    let mut app = App::open_to_select(&[loss("Work is lost")]);
    app.choose("one", "select");
    app.click_with("three", Modifiers::default());
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    let asked = app.driver.heard(&question::QUESTION).unwrap().label;
    assert_eq!(asked.as_deref(), Some("Archive 2 workspaces?"));
    app.driver.click(&question::NO);
    app.settle();
    assert_eq!(app.archived(), ["inspect one three"]);
    assert_eq!(app.picked().unwrap(), ["one", "three"], "it goes on");

    // One of them changed since the daemon looked.
    let blocked = Archived::Blocked(vec![loss("More is lost")]);
    app.asked.archives.borrow_mut().push_back(blocked);
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    app.driver.click(&question::YES);
    app.settle();
    let asked = app.driver.heard(&question::QUESTION).unwrap().label;
    assert_eq!(asked.as_deref(), Some("Archive \"one\"?"));
    app.archived();
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(app.archived(), ["archive one with all in it"]);
    let text = "2 workspaces archived";
    assert_eq!(app.message().as_deref(), Some(text));
    app.driver.click(&names::UNDO_WORKSPACE_ARCHIVE);
    assert_eq!(app.archived(), ["undo three", "undo one"]);
}

#[test]
fn the_picking_stays_while_the_daemon_looks_or_if_it_fails() {
    let mut app = App::open_to_select(&[]);
    app.asked.losses.take();
    app.choose("one", "select");
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    app.click_with("three", Modifiers::default());
    app.driver.press("escape");
    app.driver.press(ARCHIVE);
    app.settle();
    assert_eq!(app.archived(), ["inspect one"]);
    assert_eq!(app.picked().unwrap(), ["one"]);

    let mut app = App::open_to_select(&[]);
    app.choose("one", "select");
    app.asked.is_broken.set(true);
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    assert_eq!(app.message().as_deref(), Some("It took too long"));
    assert_eq!(app.picked().unwrap(), ["one"]);
    app.click_with("three", Modifiers::default());
    assert_eq!(app.picked().unwrap(), ["one", "three"]);
}

#[test]
fn a_part_that_fails_is_told_beside_the_way_back() {
    let mut app = App::open_to_select(&[]);
    app.asked
        .failures
        .borrow_mut()
        .extend(["one", "three"].map(String::from));
    app.choose("one", "select");
    app.click_with("three", Modifiers::default());
    app.click_with("four", Modifiers::default());
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    let text = "Failed to archive 2 workspaces";
    assert_eq!(app.message().as_deref(), Some(text));
    app.archived();
    app.driver.click(&names::UNDO_WORKSPACE_ARCHIVE);
    assert_eq!(app.archived(), ["undo four"]);

    // Without anything to take back, it is a message like others.
    app.choose("one", "select");
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    assert!(!app.is_there(&names::ARCHIVED));
    assert_eq!(app.message().as_deref(), Some("It took too long"));
}
