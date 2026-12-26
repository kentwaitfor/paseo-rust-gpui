//! Files of the workspace that go with a message.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use paseo_attachments_view::names as attached;
use paseo_changes::Diff;
use paseo_changes_view::names as changes;
use paseo_client::chats::Status;
use paseo_composer_view::names as composer;
use paseo_content::diff::Change;
use paseo_files_view::names as file;
use paseo_screens::FromCheckout;
use paseo_ui::names::{self as shell, Name, diff_header};
use paseo_ui::storage::storage;
use paseo_ui::tree::pressed;
use paseo_workspaces::{ExplorerView, Subject};
use serde_json::{Value, json};

use super::explorer::{beside, changed, explorer_tab, sees_changes};
use super::files::file_tab;
use super::{App, WIDE, agent_tab, list, terminal};

fn chip(path: &str) -> Name {
    attached::chip("composer-a", &format!("workspace-file:{path}"))
}

impl App {
    fn pause(&mut self) {
        self.driver.wait(Duration::from_millis(500));
    }

    /// Takes something to the chat that is to see, without letting go.
    fn bring_to_chat(&mut self, from: &Name) {
        let from = self.place(from).center();
        let to = self.place(&composer::TEXT).center();
        self.driver.carry(from, to);
        self.driver.carry_on(to);
        self.pause();
    }

    fn drop_on_chat(&mut self, from: &Name) {
        self.bring_to_chat(from);
        let to = self.place(&composer::TEXT).center();
        self.driver.let_go(to);
        self.pause();
    }

    fn add_to_chat(&mut self, row: &Name) {
        self.driver.right_click(&pressed(row));
        self.driver.click(&add(row));
        self.pause();
    }

    /// What is kept with the message for chat "a".
    fn kept_files(&mut self) -> Vec<Value> {
        self.driver.wait(Duration::from_secs(1));
        let kept = self.driver.update(|_, cx| storage(cx).read("paseo-drafts"));
        let kept: Value = serde_json::from_str(&kept.unwrap_or_default()).unwrap_or_default();
        let input = &kept["state"]["drafts"]["agent:host:a"]["input"];
        input["attachments"].as_array().cloned().unwrap_or_default()
    }
}

fn add(row: &Name) -> Name {
    Name::of(row.as_str(), "add-to-chat")
}

fn kept(path: &str) -> Value {
    json!({ "kind": "workspace_file", "path": path, "selection": { "kind": "whole_file" } })
}

/// Chat "a", and the files of its workspace in the explorer.
fn chat_and_files() -> App {
    let mut app = beside(WIDE);
    app.load("a", Status::Ready, true);
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.driver.click(&explorer_tab(ExplorerView::Files));
    app.pause();
    app.asked.take();
    app
}

/// Chat "a", and two changed files in the explorer. The second one is gone.
fn chat_and_changes() -> App {
    let mut app = sees_changes(&Rc::default());
    app.load("a", Status::Ready, true);
    let mut gone = changed("gone.rs");
    gone.change = Change::Deleted;
    app.show_checkout(FromCheckout::Changes(Diff::Files {
        files: vec![Arc::new(changed("a.rs")), Arc::new(gone)],
        is_too_large: false,
    }));
    app.pause();
    app
}

#[test]
fn a_file_is_dragged_from_the_explorer_into_the_chat() {
    let mut app = chat_and_files();
    app.bring_to_chat(&Name::of(file::row(1).as_str(), "name"));
    assert!(app.is_there(&shell::DROP_BACKDROP));
    let row = app.place(&pressed(&file::row(1))).center();
    app.driver.carry_on(row);
    app.pause();
    assert!(!app.is_there(&shell::DROP_BACKDROP));
    let to = app.place(&composer::TEXT).center();
    app.driver.let_go(to);
    app.pause();
    assert!(!app.is_there(&shell::DROP_BACKDROP));
    assert!(app.is_there(&chip("a.rs")));
    assert!(!app.is_there(&file_tab("a.rs")), "it was no click");

    // The same one goes only once.
    app.drop_on_chat(&Name::of(file::row(1).as_str(), "name"));
    assert_eq!(app.kept_files(), [kept("a.rs")]);
    app.asked.take();
    app.driver.press("enter");
    let told = app.asked.take();
    assert_eq!(told, ["send a:  + something"], "the box has the caret");
}

#[test]
fn a_file_that_comes_back_to_its_row_does_not_open() {
    let mut app = chat_and_files();
    let name = app.place(&Name::of(file::row(1).as_str(), "name"));
    let near = name.center() + gpui::point(gpui::px(12.), gpui::px(0.));
    app.driver.carry(name.center(), near);
    app.driver.let_go(near);
    app.pause();
    assert!(!app.is_there(&file_tab("a.rs")));
    app.driver.click(&pressed(&file::row(1)));
    app.pause();
    assert!(app.is_there(&file_tab("a.rs")));
}

#[test]
fn a_folder_stays_where_it_is() {
    let mut app = chat_and_files();
    app.bring_to_chat(&Name::of(file::row(0).as_str(), "name"));
    assert!(!app.is_there(&shell::DROP_BACKDROP));
}

#[test]
fn a_box_that_sends_takes_no_file_of_the_workspace() {
    let mut app = chat_and_files();
    app.asked.is_slow.set(true);
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Go");
    app.driver.press("enter");
    app.bring_to_chat(&Name::of(file::row(1).as_str(), "name"));
    assert!(!app.is_there(&shell::DROP_BACKDROP));
    let to = app.place(&composer::TEXT).center();
    app.driver.let_go(to);
    app.pause();
    assert!(!app.is_there(&chip("a.rs")));
}

#[test]
fn changed_files_are_dragged_unless_they_are_gone() {
    let mut app = chat_and_changes();
    app.bring_to_chat(&Name::of(changes::file(1).as_str(), "name"));
    assert!(!app.is_there(&shell::DROP_BACKDROP));
    let to = app.place(&composer::TEXT).center();
    app.driver.let_go(to);
    app.pause();
    app.drop_on_chat(&Name::of(changes::file(0).as_str(), "name"));
    assert_eq!(app.kept_files(), [kept("a.rs")]);
}

#[test]
fn the_header_of_a_file_is_dragged_too() {
    let mut app = chat_and_changes();
    app.driver.right_click(&pressed(&changes::file(0)));
    let beside = Name::of(changes::file(0).as_str(), "open-to-side");
    app.driver.click(&beside);
    app.pause();
    app.drop_on_chat(&diff_header(1));
    assert!(app.kept_files().is_empty(), "it is gone");
    app.drop_on_chat(&diff_header(0));
    assert_eq!(app.kept_files(), [kept("a.rs")]);
}

#[test]
fn the_menu_of_a_file_adds_it_to_the_chat_and_goes_there() {
    let mut app = chat_and_files();
    app.driver.click(&pressed(&file::row(1)));
    app.pause();
    assert!(!app.is_there(&composer::TEXT));
    app.driver.click(&agent_tab("a"));
    app.pause();
    app.add_to_chat(&file::row(1));
    assert!(app.is_there(&chip("a.rs")));
    app.asked.take();
    app.driver.press("enter");
    let told = app.asked.take();
    assert_eq!(told, ["send a:  + something"], "the box has the caret");
}

#[test]
fn the_menu_of_a_change_adds_it_too() {
    let mut app = chat_and_changes();
    app.add_to_chat(&changes::file(0));
    assert_eq!(app.kept_files(), [kept("a.rs")]);
}

#[test]
fn without_a_chat_nothing_is_offered() {
    let mut app = chat_and_files();
    app.list("one", &["t"]);
    app.driver.click(&terminal("t"));
    app.pause();
    app.driver.right_click(&pressed(&file::row(1)));
    assert!(!app.is_there(&add(&file::row(1))));
    app.driver.press("escape");
    app.driver.click(&list::tab(&Subject::Agent("a".into())));
    app.pause();
    app.driver.right_click(&pressed(&file::row(1)));
    assert!(app.is_there(&add(&file::row(1))));
}
