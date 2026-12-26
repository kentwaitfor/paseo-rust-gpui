//! Pictures in full size over the window.

use std::sync::Arc;
use std::task::Waker;
use std::time::Duration;

use gpui::{point, px};
use paseo_attachments_view::names as attached;
use paseo_client::chat::{Content, Image, Prompt, Reply, Row, Time};
use paseo_client::chats::{OpenChat, Status};
use paseo_client::directory::Turn;
use paseo_composer_view::names as composer;
use paseo_ui::names as shell;
use serde_json::json;

use super::rewind::{FRAME, ROW, said};
use super::{App, Files, WIDE, agent, row};

#[test]
fn a_large_picture_goes_with_its_chat() {
    let files = Files::new("large", &["b.png"]);
    let mut app = App::open_chat(Turn::default());
    app.drop(files.paths(&["b.png"]));
    let tray = app.driver.find(&composer::TRAY).expect("the picture");
    let picture = tray.origin + point(px(16.), tray.size.height / 2.);
    app.driver.click_at(picture);
    assert!(app.is_there(&shell::LIGHTBOX));
    app.tell(vec![
        agent("a", "one", &json!({ "title": "Other" })),
        agent("b", "one", &json!({})),
    ]);
    assert!(app.is_there(&shell::LIGHTBOX), "the chat is still there");
    app.tell(vec![agent("b", "one", &json!({}))]);
    assert!(!app.is_there(&shell::LIGHTBOX));
}

/// A chat with a sent picture that the daemon has. The daemon does not give it out yet.
fn waits_for_picture() -> App {
    let shot = json!({
        "id": "shot", "fileName": "shot.png", "mimeType": "image/png", "size": 9,
        "path": "/there/shot.png",
    });
    let prompt = Prompt {
        text: "Look".into(),
        client_id: None,
        message_id: None,
        images: vec![Image::Uploaded(
            serde_json::from_value(shot).expect("a picture"),
        )],
        attachments: vec![],
    };
    let mut app = App::open(WIDE);
    app.asked.holds.replace(Some(Waker::noop().clone()));
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.driver.click(&row("one"));
    app.look_away();
    app.load_rows("a", vec![said(Content::Prompt(prompt))]);
    app.driver.wait(Duration::from_millis(200));
    let chip = attached::open(ROW, "image:shot");
    app.driver.click(&chip);
    app
}

fn arrives(app: &mut App) {
    let waker = app.asked.holds.take().expect("it is on its way");
    waker.wake();
    app.driver.wait(Duration::from_millis(200));
}

#[test]
fn a_picture_that_is_still_to_come_opens_at_once() {
    let mut app = waits_for_picture();
    assert!(app.is_there(&shell::LIGHTBOX));
    assert!(!app.is_there(&shell::LIGHTBOX_PICTURE) && !app.is_there(&shell::LIGHTBOX_BROKEN));
    arrives(&mut app);
    assert!(app.is_there(&shell::LIGHTBOX_PICTURE));

    // Who closed it does not see it later.
    let mut app = waits_for_picture();
    app.driver.press("escape");
    arrives(&mut app);
    assert!(!app.is_there(&shell::LIGHTBOX));
}

#[test]
fn a_damaged_picture_says_so() {
    let files = Files::new("damaged", &[]);
    let damaged = files.paths(&["b.png"]).expect("a path");
    std::fs::write(&damaged[0], "no picture").expect("a file");
    let mut app = App::open_chat(Turn::default());
    app.drop(Some(damaged));
    let tray = app.driver.find(&composer::TRAY).expect("the picture");
    app.driver
        .click_at(tray.origin + point(px(16.), tray.size.height / 2.));
    app.driver.wait(Duration::from_millis(200));
    let said = app.label(&shell::LIGHTBOX_BROKEN);
    assert_eq!(said.as_deref(), Some("Couldn't load image"));
    app.driver.click(&shell::LIGHTBOX_BROKEN);
    assert!(
        app.is_there(&shell::LIGHTBOX),
        "only a press beside it closes"
    );
    app.driver.click_at(point(px(20.), px(300.)));
    assert!(!app.is_there(&shell::LIGHTBOX));
}

/// A reply that shows the picture at one path.
fn shows(time: i64) -> Arc<Row> {
    let reply = Reply {
        text: "![Now](/there/shot.png)".into(),
        message_id: None,
    };
    let mut row = said(Content::Reply(reply));
    row.id = format!("row-{time}");
    row.time = Time(time);
    Arc::new(row)
}

#[test]
fn a_later_reply_gets_what_is_in_the_file_now() {
    let mut app = App::open(WIDE);
    app.asked.revision.replace(Some("first".into()));
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.driver.click(&row("one"));
    let mut show = |times: &[i64]| {
        let mut open = OpenChat::default();
        open.is_synced = true;
        open.chat.rows.settled = times.iter().map(|time| shows(*time)).collect();
        app.follow_open("a", Status::Ready, open);
        for _ in 0..3 {
            app.driver.wait(FRAME);
        }
        let mut asked = app.asked.take();
        asked.retain(|asked| asked.starts_with("read"));
        asked
    };
    assert_eq!(show(&[5]), ["read /there/shot.png in /"]);
    // It may have been written again, but its bytes come only if so.
    let again = ["read /there/shot.png in / unless first"];
    assert_eq!(show(&[5, 7]), again);
    assert_eq!(show(&[5, 7, 9]), again);
    // Older messages are content with the newest one.
    assert!(show(&[3, 5, 7, 9]).is_empty());
}
