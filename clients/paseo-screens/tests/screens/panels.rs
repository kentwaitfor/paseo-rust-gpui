//! The files and the changes of a workspace, and what Git can do in it, with keys and from the command center.

use paseo_files_view::names as file;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::toast::TOAST;
use paseo_ui::tree::pressed;
use paseo_workspaces::{ExplorerView, Subject};
use paseo_workspaces_view::names as list;
use serde_json::json;

use crate::center::{entry, with};
use crate::explorer::{beside, explorer_tab, in_git, is_beside};
use crate::files::with_files;
use crate::{App, WIDE};

const FILES: &str = "workspace:tab:open:files";
const CHANGES: &str = "workspace:tab:open:changes";
const REVEAL: &str = "workspace:tab:reveal-in-files";

fn press(app: &mut App, letter: &str) {
    let held = match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-shift",
        Keyboard::Other => "ctrl-shift",
    };
    app.driver.press(&format!("{held}-{letter}"));
    app.settle();
}

fn look_for(app: &mut App, text: &str) {
    with(&mut app.driver, "k");
    app.driver.type_text(text);
    app.settle();
}

fn is_selected(app: &mut App, view: ExplorerView) -> bool {
    let tab = app.driver.heard(&explorer_tab(view));
    tab.is_some_and(|tab| tab.is_selected)
}

#[test]
fn the_keys_open_the_files_and_the_changes() {
    let mut app = beside(WIDE);
    press(&mut app, "g");
    assert!(!is_beside(&mut app), "there may be no Git");
    app.show_checkout(in_git());
    press(&mut app, "e");
    assert!(is_beside(&mut app));
    assert!(is_selected(&mut app, ExplorerView::Files));
    press(&mut app, "g");
    assert!(is_selected(&mut app, ExplorerView::Changes));
    press(&mut app, "g");
    assert!(is_beside(&mut app), "it does not close it");
}

#[test]
fn the_command_center_opens_them_too() {
    let mut app = beside(WIDE);
    look_for(&mut app, "open");
    assert!(app.is_there(&entry(FILES)));
    assert!(!app.is_there(&entry(CHANGES)));
    // It hears of the repository while it is open.
    app.show_checkout(in_git());
    app.settle();
    app.driver.click(&entry(CHANGES));
    app.settle();
    assert!(is_beside(&mut app));
    assert!(is_selected(&mut app, ExplorerView::Changes));
    look_for(&mut app, "open files");
    app.driver.click(&entry(FILES));
    app.settle();
    assert!(is_selected(&mut app, ExplorerView::Files));
}

#[test]
fn an_open_file_shows_in_the_explorer() {
    let mut app = with_files(&[json!({ "path": "src/a.rs" })]);
    look_for(&mut app, "reveal");
    app.of_explorer();
    app.driver.click(&entry(REVEAL));
    app.driver.wait(std::time::Duration::from_secs(1));
    let told = app.of_explorer();
    assert!(told.contains(&"list src".to_owned()), "{told:?}");
    assert!(app.is_there(&pressed(&file::row(3))));
}

#[test]
fn a_file_from_elsewhere_can_not() {
    let mut app = with_files(&[json!({ "path": "/elsewhere/a.rs" })]);
    assert!(app.is_there(&list::tab(&Subject::File("/elsewhere/a.rs".into()))));
    look_for(&mut app, "reveal");
    app.driver.click(&entry(REVEAL));
    app.settle();
    assert_eq!(
        app.label(&TOAST).as_deref(),
        Some("This file is outside the workspace")
    );
    assert!(!is_beside(&mut app));
}

#[test]
fn the_command_center_does_what_git_can() {
    let commit = "workspace:git:commit";
    let mut app = beside(WIDE);
    look_for(&mut app, "commit");
    assert!(!app.is_there(&entry(commit)));
    app.driver.press("escape");
    app.show_checkout(in_git());
    look_for(&mut app, "commit");
    app.of_explorer();
    app.driver.click(&entry(commit));
    app.settle();
    let told = app.of_explorer();
    assert!(told.contains(&"Commit".to_owned()), "{told:?}");
    assert_eq!(app.label(&TOAST).as_deref(), Some("Committed"));
}
