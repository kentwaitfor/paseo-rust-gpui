//! Links to files and folders in the texts of a chat.

use paseo_client::chat::{Content, Position, Reply, Row, Time};
use paseo_files_view::names as file;
use paseo_ui::names as shell;

use super::files::{file_tab, of_files, with_files};
use super::panes::right;
use super::*;

/// Workspace "one" with a chat, in which the agent said only this.
pub fn said(text: &str) -> App {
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

pub fn press(app: &mut App) -> Vec<String> {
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
    let told = press(&mut app);
    assert_eq!(told.first().map(String::as_str), Some("list src in /repo"));
    // The explorer opens it.
    assert!(told.contains(&"tree of /repo".to_owned()), "{told:?}");
    assert_eq!(told.last().map(String::as_str), Some("list src"));
    let explorer = app.label(&shell::EXPLORER_TOGGLE);
    assert_eq!(explorer.as_deref(), Some("Close Explorer sidebar"));
    assert!(!app.is_there(&file_tab("src")));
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

/// A file of workspace "one" with this text, and where its text starts.
fn written(text: &str) -> (App, gpui::Point<Pixels>) {
    let mut app = with_files(&[json!({ "path": "docs/a.md" })]);
    app.find_file("docs/a.md", text);
    app.look_away();
    app.asked.take();
    let page = app.driver.find(&file::MARKDOWN).expect("the page");
    (app, page.origin + point(px(12.), px(12.)))
}

#[test]
fn a_file_leads_to_others_like_a_chat() {
    let (mut app, at) = written("`a.rs:7`");
    let place = ("a.rs".into(), "deep/a.rs".into());
    app.asked.files.places.borrow_mut().extend([place]);
    app.driver.move_mouse(at);
    settle(&mut app);
    assert_eq!(of_files(&app), ["find a.rs in /repo"]);
    app.driver.click_at(at);
    settle(&mut app);
    let told = of_files(&app);
    assert_eq!(told[0], "open deep/a.rs in /repo", "it was found before");

    // A folder starts from that of the file.
    let (mut app, at) = written("[there](more)");
    let folder = "docs/more".to_owned();
    app.asked.files.folders.borrow_mut().insert(folder);
    app.driver.click_at(at);
    settle(&mut app);
    let told = of_files(&app);
    assert_eq!(told[0], "list docs/more in /repo");
    assert_eq!(told.last().map(String::as_str), Some("list docs/more"));
}

#[test]
fn a_file_shows_pictures_of_the_web() {
    let mut app = with_files(&[json!({ "path": "a.md" })]);
    app.find_file("a.md", "![A sun](https://example.com/sun.svg)");
    let told = of_files(&app);
    let load = "load https://example.com/sun.svg".to_owned();
    assert!(told.contains(&load), "{told:?}");
}

#[test]
fn a_path_in_a_terminal_opens_a_file() {
    let mut app = with_terminal();
    let place = ("b.rs".into(), "src/b.rs".into());
    app.asked.files.places.borrow_mut().extend([place]);
    let output = b"\x01\x07./b.rs:3 ./gone.rs";
    app.show("t", FromTerminal::Frame(output.as_slice().into()));
    settle(&mut app);
    let surface = app.driver.find(&SURFACE).expect("the terminal");
    let at = surface.origin + point(px(30.), px(12.));
    app.asked.take();
    app.driver.move_mouse(at);
    settle(&mut app);
    assert_eq!(app.asked.take(), ["find b.rs in /", "find gone.rs in /"]);
    app.driver.click_at(at);
    settle(&mut app);
    let told = of_files(&app);
    assert!(told.contains(&"open /src/b.rs in /".into()), "{told:?}");
    assert!(!app.is_there(&right()));

    // With this key, it stands beside the terminal.
    app.driver.click(&terminal("t"));
    app.driver.move_mouse(at);
    settle(&mut app);
    app.driver.click_at_holding(at, gpui::Modifiers::control());
    settle(&mut app);
    let tab = app.place(&file_tab("/src/b.rs")).center();
    assert!(app.place(&right()).contains(&tab));
}

#[test]
fn a_link_in_a_chat_opens_at_the_side_if_the_user_chose_that() {
    let mut app = said("[there](/repo/src/a.rs:70)");
    let reading = paseo_screens::Reading {
        beside: paseo_screens::Beside {
            chat_files: true,
            ..Default::default()
        },
        ..Default::default()
    };
    app.driver.update(|_, cx| reading.set(cx));
    press(&mut app);
    let tab = app.place(&file_tab("src/a.rs")).center();
    assert!(app.place(&right()).contains(&tab));
}

/// Where the link leads, beside the only link of the only text.
fn has_tooltip(app: &mut App) -> bool {
    app.is_there(&Name::of("link-tooltip", format!("{}-0-0", usize::MAX / 2)))
}

#[test]
fn where_a_link_leads_does_not_show_over_the_file_that_it_opened() {
    let mut app = said("[there](/repo/src/a.rs)");
    let link = start(&mut app);
    for _ in 0..2 {
        app.driver.move_mouse(link);
        app.driver.wait(Duration::from_millis(500));
        app.driver.wait(Duration::ZERO);
        assert!(has_tooltip(&mut app));
        app.look_away();
        assert!(!has_tooltip(&mut app));
    }
    app.driver.move_mouse(link);
    app.driver.wait(Duration::from_millis(500));
    app.driver.wait(Duration::ZERO);
    press(&mut app);
    app.find_file("src/a.rs", "x");
    assert!(app.is_there(&file::FILE_CURSOR));
    assert!(!has_tooltip(&mut app));

    app.driver.click(&agent_tab("a"));
    app.look_away();
    app.driver.move_mouse(link);
    app.driver.wait(Duration::from_millis(500));
    app.driver.wait(Duration::ZERO);
    assert!(has_tooltip(&mut app));
    app.driver.click(&file_tab("src/a.rs"));
    settle(&mut app);
    assert!(!has_tooltip(&mut app));
}
