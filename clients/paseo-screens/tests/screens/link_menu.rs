//! What the user can do with a link in a text, after a right click.

use std::time::Duration;

use gpui::{Pixels, Point, px};
use paseo_files_view::names as file;
use paseo_ui::link_menu::{COPY, LINK_MENU, OPEN, OPEN_IN_PASEO, OPEN_TO_SIDE};
use paseo_ui::names::Name;
use paseo_ui::toast::TOAST;
use serde_json::json;

use super::browsing::browsing;
use super::files::{file_tab, of_files, with_files, with_kept_files};
use super::links;
use super::*;

/// The page of a file that has only this text, in workspace "one".
fn shows(app: &mut App, text: &str) -> Point<Pixels> {
    app.find_file("docs/a.md", text);
    app.look_away();
    let page = app.driver.find(&file::MARKDOWN).expect("the page");
    app.asked.take();
    page.origin + gpui::point(px(12.), px(12.))
}

fn with_file() -> App {
    with_files(&[json!({ "path": "docs/a.md" })])
}

/// Opens the menu of a link to there.
fn menu_of(app: &mut App, link: &str) {
    menu_in(app, &format!("[there]({link})"));
}

fn menu_in(app: &mut App, text: &str) {
    let at = shows(app, text);
    app.driver.right_click_at(at);
    app.driver.wait(Duration::from_millis(200));
}

fn choose(app: &mut App, entry: &Name) {
    app.driver.click(entry);
    app.driver.wait(Duration::from_millis(200));
    assert!(!app.is_there(&LINK_MENU));
}

fn of_file(action: &str) -> Name {
    Name::of(LINK_MENU.as_str(), action)
}

fn copied(app: &mut App) -> Option<String> {
    let item = app.driver.update(|_, cx| cx.read_from_clipboard());
    item.and_then(|item| item.text())
}

#[test]
fn a_link_to_the_web_opens_outside_or_is_copied() {
    let mut app = with_file();
    menu_of(&mut app, "https://example.com/a");
    // This app has no browser tabs.
    assert!(!app.is_there(&OPEN_IN_PASEO));
    assert_eq!(app.label(&OPEN).as_deref(), Some("Open in default browser"));
    choose(&mut app, &OPEN);
    let opened = app.driver.opened_url();
    assert_eq!(opened.as_deref(), Some("https://example.com/a"));
    menu_of(&mut app, "https://example.com/a");
    choose(&mut app, &COPY);
    assert_eq!(copied(&mut app).as_deref(), Some("https://example.com/a"));
    assert!(app.is_there(&TOAST));
}

#[test]
fn a_link_to_the_web_opens_in_a_tab() {
    let kept = with_kept_files(&[json!({ "path": "docs/a.md" })]);
    let (mut app, program) = browsing(&kept);
    menu_of(&mut app, "https://example.com/a");
    choose(&mut app, &OPEN_IN_PASEO);
    assert_eq!(program.opened(), ["https://example.com/a"]);
    assert_eq!(app.page_addresses(), ["https://example.com/a"]);
    assert_eq!(app.driver.opened_url(), None);
}

#[test]
fn other_programs_and_places_in_the_app_have_their_own_words() {
    let mut app = with_file();
    menu_of(&mut app, "mailto:someone@example.com");
    assert_eq!(app.label(&OPEN).as_deref(), Some("Open in external app"));

    let mut app = with_file();
    menu_of(&mut app, "paseo://h/host/agent/a");
    assert!(app.is_there(&OPEN_IN_PASEO) && !app.is_there(&OPEN));

    let mut app = with_file();
    // Nothing may open this one.
    menu_of(&mut app, "javascript:alert(1)");
    assert!(!app.is_there(&LINK_MENU));
}

#[test]
fn a_link_to_a_file_has_the_menu_of_files() {
    let mut app = with_file();
    menu_of(&mut app, "b.rs#L2");
    assert!(app.is_there(&OPEN_TO_SIDE) && app.is_there(&of_file("download")));
    choose(&mut app, &of_file("copy-relative-path"));
    assert_eq!(copied(&mut app).as_deref(), Some("docs/b.rs"));
    menu_of(&mut app, "b.rs#L2");
    choose(&mut app, &of_file("copy-path"));
    assert_eq!(copied(&mut app).as_deref(), Some("/repo/docs/b.rs"));
    menu_of(&mut app, "b.rs#L2");
    app.asked.take();
    choose(&mut app, &OPEN_TO_SIDE);
    assert_eq!(
        of_files(&app),
        ["open docs/b.rs in /repo", "look at docs/b.rs"]
    );
    // Both are to see.
    assert!(app.is_there(&file_tab("docs/a.md")) && app.is_there(&file_tab("docs/b.rs")));
    assert_eq!(app.driver.opened_url(), None);
}

#[test]
fn the_menu_settles_on_what_is_really_there() {
    let mut app = with_file();
    app.asked
        .files
        .folders
        .borrow_mut()
        .insert("docs/src".into());
    app.asked.files.waits.set(true);
    menu_of(&mut app, "src");
    // Nobody knows yet that it is a folder.
    assert!(app.is_there(&OPEN) && app.is_there(&of_file("download")));
    choose(&mut app, &of_file("copy-relative-path"));
    assert_eq!(copied(&mut app), None);
    app.asked.files.answer_now();
    app.driver.wait(Duration::from_millis(200));
    assert_eq!(copied(&mut app).as_deref(), Some("docs/src"));
    menu_of(&mut app, "src");
    assert!(!app.is_there(&OPEN) && !app.is_there(&of_file("download")));

    // It is somewhere in the workspace.
    let mut app = with_file();
    let place = ("b.md".into(), "deep/b.md".into());
    app.asked.files.places.borrow_mut().extend([place]);
    menu_in(&mut app, "`b.md:3`");
    choose(&mut app, &of_file("copy-relative-path"));
    assert_eq!(copied(&mut app).as_deref(), Some("deep/b.md"));
}

#[test]
fn what_is_nowhere_has_no_path() {
    let mut app = with_file();
    menu_in(&mut app, "`c.md:3`");
    choose(&mut app, &of_file("copy-path"));
    assert_eq!(copied(&mut app), None);
    assert_eq!(
        app.label(&TOAST).as_deref(),
        Some("No file found for c.md:3")
    );
}

#[test]
fn links_in_a_chat_have_the_menu_too() {
    let mut app = links::said("[there](https://example.com/a)");
    links::ask(&mut app);
    choose(&mut app, &COPY);
    assert_eq!(copied(&mut app).as_deref(), Some("https://example.com/a"));

    let mut app = links::said("[there](docs/b.rs#L2)");
    links::ask(&mut app);
    assert!(app.is_there(&OPEN_TO_SIDE) && app.is_there(&of_file("download")));
    choose(&mut app, &of_file("copy-relative-path"));
    assert_eq!(copied(&mut app).as_deref(), Some("docs/b.rs"));
}

#[test]
fn a_finger_opens_the_menu_of_a_link_in_a_chat_and_selects_other_text() {
    let mut app = links::said("[there](https://example.com/a)");
    links::rest(&mut app);
    assert!(app.is_there(&LINK_MENU));
    choose(&mut app, &COPY);
    assert_eq!(copied(&mut app).as_deref(), Some("https://example.com/a"));

    let mut app = links::said("there it is");
    links::rest(&mut app);
    assert!(!app.is_there(&LINK_MENU));
    app.driver.click(&Name::of("selection", "copy"));
    assert_eq!(copied(&mut app).as_deref(), Some("there"));
}
