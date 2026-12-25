//! Links to files and folders in the texts of a chat.

use paseo_client::chat::{Content, Position, Reply, Row, Time};
use paseo_files_view::names as file;

use super::files::{file_tab, of_files};
use super::*;

/// Workspace "one" with a chat, in which the agent said only this.
fn said(text: &str) -> App {
    let mut app = App::open(WIDE);
    let own = agent("a", "one", &json!({ "cwd": "/repo" }));
    app.tell_files(vec![own], true);
    app.driver.click(&row("one"));
    app.look_away();
    app.load_rows("a", vec![reply(text)]);
    settle(&mut app);
    app.asked.take();
    app
}

fn reply(text: &str) -> Row {
    Row {
        id: "said".into(),
        position: Some(Position {
            epoch: "epoch".into(),
            start: 1,
            seq: 1,
        }),
        turn: None,
        time: Time(0),
        metrics: vec![],
        content: Content::Reply(Reply {
            text: text.into(),
            message_id: None,
        }),
    }
}

fn settle(app: &mut App) {
    app.driver.wait(Duration::from_millis(200));
}

/// The first word of the text.
fn start(app: &mut App) -> gpui::Point<Pixels> {
    let text = app.driver.find(&chat::reply("said")).expect("the text");
    text.origin + point(px(24.), px(16.))
}

fn press(app: &mut App) -> Vec<String> {
    let start = start(app);
    app.driver.click_at(start);
    settle(app);
    of_files(app)
}

fn message(app: &mut App) -> Option<String> {
    app.label(&TOAST)
}

#[test]
fn a_link_opens_a_file_at_its_line() {
    let mut app = said("[there](/repo/src/a.rs:70)");
    assert_eq!(
        press(&mut app),
        ["open src/a.rs in /repo", "look at src/a.rs"]
    );
    app.find_file("src/a.rs", &"x\n".repeat(99));
    let cursor = app.label(&file::FILE_CURSOR);
    assert_eq!(cursor.as_deref(), Some("Line 70, column 1"));
}

#[test]
fn a_name_in_code_is_looked_for() {
    let mut app = said("`a.rs:7`");
    let place = ("a.rs".into(), "deep/src/a.rs".into());
    app.asked.files.places.borrow_mut().extend([place]);
    // The mouse asks before anybody presses.
    let start = start(&mut app);
    app.driver.move_mouse(start);
    settle(&mut app);
    assert_eq!(of_files(&app), ["find a.rs in /repo"]);
    assert_eq!(
        press(&mut app),
        [
            // The original does not know that it has just done that.
            "find deep/src/a.rs in /repo",
            "open deep/src/a.rs in /repo",
            "look at deep/src/a.rs"
        ]
    );
    assert!(app.is_there(&file_tab("deep/src/a.rs")));
}

#[test]
fn a_name_that_nobody_finds_is_told() {
    let mut app = said("`gone.rs:7`");
    press(&mut app);
    let told = message(&mut app);
    assert_eq!(told.as_deref(), Some("No file found for gone.rs:7"));
    assert!(app.asked.files.places.borrow().is_empty());
}

#[test]
fn a_file_is_also_found_in_a_folder_below() {
    let mut app = said("[there](schema/x.md)");
    let place = ("schema/x.md".into(), "inner/schema/x.md".into());
    app.asked.files.places.borrow_mut().extend([place]);
    assert_eq!(
        press(&mut app),
        [
            "list schema/x.md in /repo",
            "find schema/x.md in /repo",
            "open inner/schema/x.md in /repo",
            "look at inner/schema/x.md"
        ]
    );
}

#[test]
fn a_folder_opens_no_tab() {
    let mut app = said("[there](src)");
    app.asked.files.folders.borrow_mut().insert("src".into());
    assert_eq!(press(&mut app), ["list src in /repo"]);
    assert_eq!(message(&mut app), None);

    let mut app = said("[there](/etc)");
    app.asked.files.folders.borrow_mut().insert("/etc".into());
    assert_eq!(press(&mut app), ["list /etc in /"]);
    let told = message(&mut app);
    assert_eq!(told.as_deref(), Some("/etc is outside this workspace"));
}

#[test]
fn an_answer_that_comes_too_late_opens_nothing() {
    let mut app = said("[there](a.rs)");
    app.asked.files.waits.set(true);
    assert_eq!(press(&mut app), ["list a.rs in /repo"]);
    app.driver.click(&row("two"));
    app.asked.files.answer_now();
    settle(&mut app);
    app.driver.click(&row("one"));
    settle(&mut app);
    assert_eq!(of_files(&app), Vec::<String>::new());
    assert!(!app.is_there(&file_tab("a.rs")));
    assert_eq!(message(&mut app), None);
}
