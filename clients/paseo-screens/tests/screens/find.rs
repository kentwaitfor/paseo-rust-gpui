//! Looking for a text in a chat.

use std::time::Duration;

use paseo_chat_view::names as chat;
use paseo_client::chat::{Content, Reply};
use paseo_client::directory::Turn;
use paseo_composer_view::names as composer;
use paseo_ui::find_bar;
use paseo_ui::shortcut::Keyboard;
use serde_json::json;

use super::rewind::{FRAME, show_row};
use super::{App, WHILE, agent, agent_tab};

/// The key that looks for a text.
pub(crate) fn find(app: &mut App) {
    app.driver.press(match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-f",
        Keyboard::Other => "ctrl-f",
    });
    app.driver.wait(FRAME);
}

/// A chat with the letters "Hello there" from the agent.
fn open_searchable() -> App {
    let mut app = App::open_chat(Turn::default());
    let reply = Reply {
        text: "Hello there".into(),
        message_id: None,
    };
    show_row(&mut app, Content::Reply(reply));
    app.asked.take();
    app
}

#[test]
fn the_daemon_looks_for_what_is_written_in_the_bar() {
    let mut app = open_searchable();
    app.driver.click(&composer::TEXT);
    find(&mut app);
    app.driver.type_text("hello");
    app.driver.wait(Duration::from_millis(130));
    assert_eq!(app.asked.take(), ["search a from None: hello"]);
    assert_eq!(app.written(), "", "the bar has the keyboard");
    app.driver.wait(WHILE);
    app.driver.wait(FRAME);
    let bar = app.driver.heard(&find_bar::Names::found(&chat::FIND));
    assert_eq!(bar.and_then(|bar| bar.value).as_deref(), Some("1 of 2"));

    app.driver.press("enter");
    app.driver.wait(FRAME);
    assert_eq!(app.asked.take(), ["jump a to 9"], "that part is not here");
}

#[test]
fn the_bar_stays_away_while_something_is_open_over_the_window() {
    let mut app = open_searchable();
    app.driver.right_click(&agent_tab("a"));
    find(&mut app);
    assert!(!app.is_there(&chat::FIND));
    app.driver.press("escape");
    find(&mut app);
    assert!(app.is_there(&chat::FIND));
}

#[test]
fn looking_for_a_text_ends_with_another_tab() {
    let mut app = open_searchable();
    let placed = |id: &str| agent(id, "one", &json!({}));
    app.tell(vec![placed("a"), placed("b")]);
    find(&mut app);
    assert!(app.is_there(&chat::FIND));
    app.driver.click(&agent_tab("b"));
    app.driver.click(&agent_tab("a"));
    assert!(!app.is_there(&chat::FIND));
}
