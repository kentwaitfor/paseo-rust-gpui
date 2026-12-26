//! Going back to an earlier message.

use std::sync::Arc;
use std::task::Waker;
use std::time::Duration;

use paseo_chat_view::names as chat;
use paseo_client::chat::{Content, Image, Position, Prompt, Row, Time};
use paseo_client::chats::{OpenChat, Status};
use paseo_composer_view::names as composer;
use paseo_protocol::AgentAttachment;
use paseo_ui::names::Name;
use serde_json::json;

use paseo_ui::shortcut::Keyboard;

use super::{App, WIDE, agent, from, kept, row};

pub(crate) const ROW: &str = "row";
pub(crate) const FRAME: Duration = Duration::from_millis(16);

/// A chat with a message that came with a picture and a file, and an agent that can go back.
fn open_rewindable() -> App {
    let mut app = App::open(WIDE);
    let mut own = agent("a", "one", &json!({}));
    own.said.capabilities.supports_rewind_conversation = Some(true);
    own.said.capabilities.supports_rewind_files = Some(true);
    app.tell(vec![own]);
    app.driver.click(&row("one"));
    let picture = json!({
        "id": "p", "fileName": "shot.svg", "mimeType": "image/svg+xml", "size": 1,
        "path": "/there/shot.svg",
    });
    let prompt = Prompt {
        text: "Before".into(),
        message_id: Some("m".into()),
        images: vec![Image::Uploaded(from(picture))],
        attachments: vec![AgentAttachment::UploadedFile(Box::new(kept("a.csv")))],
        ..Prompt::default()
    };
    show_row(&mut app, Content::Prompt(prompt));
    app.asked.take();
    app
}

/// The first row of a chat.
pub(crate) fn said(content: Content) -> Row {
    Row {
        id: ROW.into(),
        position: Some(Position {
            epoch: "epoch".into(),
            start: 1,
            seq: 1,
        }),
        turn: None,
        time: Time(0),
        metrics: vec![],
        content,
    }
}

/// Fills the chat with `a` with this alone.
pub(crate) fn show_row(app: &mut App, content: Content) {
    let mut open = OpenChat::default();
    open.is_synced = true;
    open.chat.rows.settled = [Arc::new(said(content))].into_iter().collect();
    app.follow_open("a", Status::Ready, open);
    app.driver.wait(FRAME);
}

fn rewind(app: &mut App, with: &Name) {
    app.driver.click(&chat::rewind(ROW));
    app.driver.click(with);
    app.driver.wait(FRAME);
}

#[test]
fn a_message_that_the_agent_goes_back_to_comes_into_the_box() {
    let mut app = open_rewindable();
    rewind(&mut app, &chat::REWIND_CONVERSATION);
    let asked = app.asked.take();
    assert_eq!(
        asked,
        [
            "read /there/shot.svg in /",
            "rewind a to m with Conversation"
        ],
    );
    assert!(!app.is_there(&chat::REWIND_MENU));
    assert_eq!(app.written(), "Before");
    assert!(app.driver.has_focus(&composer::TEXT));
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["send a: Before + shot.svg + a.csv"]);
}

#[test]
fn what_is_written_stays_when_the_agent_goes_back() {
    let mut app = open_rewindable();
    app.driver.type_text("Mine");
    rewind(&mut app, &chat::REWIND_CONVERSATION);
    assert_eq!(app.written(), "Mine");
}

#[test]
fn the_message_stays_in_the_chat_when_only_files_go_back() {
    let mut app = open_rewindable();
    rewind(&mut app, &chat::REWIND_FILES);
    assert_eq!(app.asked.take(), ["rewind a to m with Files"]);
    assert_eq!(app.written(), "");
}

#[test]
fn it_says_why_the_agent_could_not_go_back() {
    let mut app = open_rewindable();
    app.asked.is_broken.set(true);
    rewind(&mut app, &chat::REWIND_CONVERSATION);
    assert_eq!(app.said(), "It took too long");
    assert_eq!(app.written(), "");
    assert!(!app.is_there(&chat::REWIND_MENU));
}

#[test]
fn nothing_is_sent_while_the_agent_goes_back() {
    let mut app = open_rewindable();
    app.driver.type_text("Newer");
    let later = app.asked.rewinds_later.clone();
    later.replace(Some(Waker::noop().clone()));
    rewind(&mut app, &chat::REWIND_CONVERSATION);
    app.asked.take();
    app.driver.update(|window, cx| window.blur(cx));
    app.driver.press(match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-l",
        Keyboard::Other => "ctrl-l",
    });
    assert!(app.driver.has_focus(&composer::TEXT));
    app.driver.press("enter");
    assert!(app.asked.take().is_empty());
    let waker = later.take().expect("it waits");
    waker.wake();
    app.driver.wait(FRAME);
    // Only the new line of the key came in.
    assert_eq!(app.written(), "Newer\n");
    app.driver.click(&composer::SEND);
    assert_eq!(app.asked.take(), ["send a: Newer"]);
}
