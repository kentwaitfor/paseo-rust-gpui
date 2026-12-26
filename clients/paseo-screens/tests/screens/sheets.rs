//! What a narrow window shows over the tabs: files, and what agents started.

use std::time::Duration;

use paseo_client::chats::Status;
use paseo_composer_view::names as composer;
use paseo_files_view::names as file;
use paseo_tab_sheets_view::names::{self as sheet, sheet as sheet_of};
use paseo_ui::names::{self as shell, Name};
use paseo_ui::question::{NO, QUESTION, YES};
use paseo_ui::tree::pressed;
use paseo_workspaces::{ExplorerView, Subject};
use paseo_workspaces_view::names as list;
use serde_json::json;

use super::explorer::{beside, explorer_tab, is_beside};
use super::files::of_files;
use super::subagents::{child, inside};
use super::{App, PHONE, WIDE, agent_tab};

const FACTS: Name = list::AGENT_SUBTITLE;

fn own_file() -> Subject {
    Subject::File("a.rs".into())
}

fn agent_of(id: &str) -> Subject {
    Subject::Agent(id.into())
}

fn of(id: &str) -> Name {
    Name::of(list::SUBAGENT, id)
}

impl App {
    fn rest(&mut self) {
        self.driver.wait(Duration::from_secs(1));
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.rest();
    }

    fn has_sheet(&mut self, subject: &Subject) -> bool {
        self.is_there(&sheet_of(subject))
    }
}

/// A phone where the user picked a file in the explorer.
fn with_file() -> App {
    let mut app = beside(PHONE);
    app.click(&shell::EXPLORER_TOGGLE);
    app.click(&explorer_tab(ExplorerView::Files));
    app.click(&pressed(&file::row(1)));
    app.find_file("a.rs", "one");
    app.rest();
    app
}

/// A phone with the chat of "a", which started "b" itself and "in" through its provider.
fn with_subagents() -> App {
    let agents = vec![child("b", "one", &json!({ "model": "fast" }))];
    let mut app = App::with_children(agents, vec![inside("in", "running")]);
    app.driver.resize(PHONE);
    app.rest();
    // The wide window made tabs of none of them.
    assert!(!app.has_sheet(&agent_of("b")));
    app.asked.take();
    app
}

#[test]
fn a_file_is_over_the_tabs_until_it_is_closed() {
    let mut app = with_file();
    assert!(app.has_sheet(&own_file()));
    assert!(!is_beside(&mut app), "the explorer went");
    assert!(!app.is_there(&sheet::OPEN_AS_TAB));
    app.click(&sheet::CLOSE);
    assert!(!app.has_sheet(&own_file()));
    app.driver.resize(WIDE);
    assert!(!app.is_there(&list::tab(&own_file())));
}

#[test]
fn a_file_with_changes_leaves_only_after_a_question() {
    let mut app = with_file();
    app.click(&file::EDITOR);
    app.driver.press("secondary-down");
    app.driver.type_text(" two");
    app.click(&sheet::CLOSE);
    assert!(app.is_there(&QUESTION));
    app.click(&NO);
    assert!(app.has_sheet(&own_file()), "it came back");

    app.click(&file::EDITOR);
    app.driver.press("secondary-down");
    app.driver.type_text(" three");
    app.click(&sheet::CLOSE);
    of_files(&app);
    app.click(&YES);
    assert!(!app.has_sheet(&own_file()));
    let told = of_files(&app);
    assert!(
        !told.iter().any(|told| told.starts_with("write")),
        "{told:?}"
    );
}

#[test]
fn the_menu_of_a_file_shows_it_in_the_tree() {
    let mut app = with_file();
    app.click(&sheet::FILE_MENU_BUTTON);
    app.click(&Name::of(sheet::FILE_MENU.as_str(), "reveal-in-files"));
    assert!(!app.has_sheet(&own_file()));
    assert!(is_beside(&mut app));
}

#[test]
fn a_wide_window_makes_tabs_of_sheets() {
    let mut app = with_file();
    app.driver.resize(WIDE);
    app.rest();
    assert!(!app.has_sheet(&own_file()));
    assert!(app.is_there(&list::tab(&own_file())));
    app.driver.resize(PHONE);
    app.rest();
    assert!(!app.has_sheet(&own_file()), "it stays a tab");
}

#[test]
fn a_subagent_is_in_the_place_of_its_list() {
    let mut app = with_subagents();
    app.click(&list::SUBAGENTS);
    app.click(&of("b"));
    assert!(
        app.asked
            .take()
            .iter()
            .any(|told| told.contains("view") && told.contains('b'))
    );
    app.load("b", Status::Ready, true);
    app.rest();
    assert!(app.is_there(&FACTS));
    assert!(app.is_there(&list::PARENT));
    assert!(!app.is_there(&of("b")), "the list is behind it");

    app.click(&sheet::BACK);
    assert!(app.is_there(&of("b")));
    assert!(!app.is_there(&list::PARENT));

    app.click(&of("in"));
    assert!(app.is_there(&list::PARENT));
    assert!(!app.is_there(&sheet::OPEN_AS_TAB));
    app.click(&list::OPEN_PARENT);
    assert!(!app.is_there(&list::PARENT));
    assert!(!app.is_there(&list::SUBAGENTS_PANEL));
    assert!(app.is_there(&composer::TEXT));
}

#[test]
fn a_subagent_gets_its_box_in_a_tab() {
    let mut app = with_subagents();
    app.click(&list::SUBAGENTS);
    app.click(&of("b"));
    app.load("b", Status::Ready, true);
    app.rest();
    app.click(&sheet::OPEN_AS_TAB);
    assert!(!app.is_there(&list::PARENT));
    assert!(!app.is_there(&FACTS));
    assert!(app.is_there(&composer::TEXT));
    app.driver.resize(WIDE);
    app.rest();
    assert!(app.is_there(&agent_tab("b")));
}
