//! Comments on changes, and how they come to an agent.

use std::sync::Arc;
use std::time::Duration;

use gpui::point;
use paseo_attachments_view::names as attached;
use paseo_changes::Diff;
use paseo_changes_view::names as changes;
use paseo_client::chats::Status;
use paseo_composer_view::names as composer;
use paseo_content::changes::Kind;
use paseo_content::diff::{Body, Hunk, Line, Span};
use paseo_screens::FromCheckout;
use paseo_ui::names::{DIFF_COMMENT, Name, diff_header};
use paseo_ui::tree::pressed;
use paseo_workspaces::Subject;

use super::explorer::{changed, sees_changes};
use super::{App, Rc, agent_tab, list, px};

/// One line was added.
fn one_line() -> FromCheckout {
    let mut file = changed("a.rs");
    file.body = Body::Hunks(vec![Hunk {
        old: Span { start: 7, count: 0 },
        new: Span { start: 7, count: 1 },
        lines: vec![Line {
            kind: Kind::Added,
            text: "after".into(),
            pieces: vec![],
        }],
    }]);
    FromCheckout::Changes(Diff::Files {
        files: vec![Arc::new(file)],
        is_too_large: false,
    })
}

/// The changes are in a tab, and chat "a" waits behind it.
fn with_changes() -> App {
    let mut app = sees_changes(&Rc::default());
    app.load("a", Status::Ready, true);
    app.show_checkout(one_line());
    app.driver.click(&pressed(&changes::file(0)));
    app.driver.wait(Duration::from_secs(1));
    app
}

fn comment(app: &mut App, text: &str) {
    let header = app.driver.find(&diff_header(0)).expect("a header");
    let line = header.bottom_left() + point(px(100.), px(9.));
    // The card of the workspace is still over the line. It goes once the mouse has left its row.
    for _ in 0..3 {
        app.driver.move_mouse(line + point(px(0.), px(60.)));
        app.driver.wait(Duration::from_millis(400));
    }
    app.driver.move_mouse(line);
    app.driver.click(&DIFF_COMMENT);
    app.driver.wait(Duration::from_millis(400));
    app.driver.type_text(text);
    app.driver.press("ctrl-enter");
    app.driver.wait(Duration::from_millis(400));
}

/// What goes with the next message of chat "a" for a comment with this text.
fn chip(text: &str) -> String {
    let place = "review:server=host:workspace=one:mode=all:base=main:ignoreWhitespace=false";
    format!("review:{place}:\"a.rs\" New 7 {text:?}")
}

#[test]
fn comments_go_with_the_next_message_of_a_chat() {
    let mut app = with_changes();
    comment(&mut app, "Why?");
    app.driver.click(&agent_tab("a"));
    app.driver.wait(Duration::from_millis(400));
    let remove = attached::remove("composer-a", &chip("Why?"));
    assert!(app.is_there(&remove));

    // It is only hidden in this chat.
    app.driver.click(&remove);
    assert!(!app.is_there(&remove));
    app.driver.click(&list::tab(&Subject::Changes));
    app.driver.wait(Duration::from_secs(1));
    assert!(app.is_there(&changes::FEEDBACK));
    comment(&mut app, "And why?");
    app.driver.click(&agent_tab("a"));
    app.driver.wait(Duration::from_millis(400));
    app.asked.take();
    app.driver.click(&composer::TEXT);
    app.driver.press("enter");
    app.driver.wait(Duration::from_millis(400));
    assert_eq!(app.asked.take(), ["send a:  + something"]);
    app.driver.click(&list::tab(&Subject::Changes));
    app.driver.wait(Duration::from_secs(1));
    assert!(!app.is_there(&changes::FEEDBACK), "the agent has them");
}

#[test]
fn comments_are_sent_from_the_changes() {
    let mut app = with_changes();
    comment(&mut app, "Why?");
    app.asked.take();
    app.driver.click(&changes::FEEDBACK);
    app.driver.wait(Duration::from_millis(400));
    app.driver
        .click(&Name::of(changes::FEEDBACK_MENU.as_str(), "b"));
    app.driver.wait(Duration::from_millis(400));
    let told = app.asked.take();
    let sent: Vec<_> = told
        .iter()
        .filter(|told| told.starts_with("send"))
        .collect();
    assert_eq!(sent.len(), 1, "{told:?}");
    assert!(sent[0].starts_with("send b: ") && sent[0].ends_with(" + something"));
    assert!(!app.is_there(&changes::FEEDBACK), "the agent has them");
}
