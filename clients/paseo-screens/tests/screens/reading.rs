//! What a user sees of a chat: as chosen, and where it was left. The second part is from browser tests of the original,
//! `agent-scroll-return.spec.ts`.

use super::*;

use gpui::{PlatformInput, ScrollDelta, ScrollEvent};
use paseo_client::chat::{Content, Coverage, Reply, Thought};
use paseo_screens::{Display, Reading, Shows};

use super::rewind::{FRAME, ROW, said, show_row};

const PHONE: Size<Pixels> = size(px(390.), px(844.));

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.driver.wait(FRAME);
    }
}

/// A chat with this many replies.
fn long(replies: i64) -> OpenChat {
    let mut open = OpenChat::default();
    open.is_synced = true;
    let row = |at: i64| {
        let mut row = said(Content::Reply(Reply {
            text: format!("Reply {at}, with some words. ").repeat(20),
            message_id: None,
        }));
        row.id = format!("reply-{at}");
        if let Some(position) = &mut row.position {
            (position.start, position.seq) = (at, at);
        }
        Arc::new(row)
    };
    open.chat.coverage = Some(Coverage {
        epoch: "epoch".into(),
        start: 0,
        end: replies,
        segment: None,
        islands: vec![],
    });
    open.chat.rows.settled = (0..replies).map(row).collect();
    open
}

fn reply(at: i64) -> Name {
    chat::reply(&format!("reply-{at}"))
}

/// An app with a long chat in the first of two tabs.
fn open_long(window: Size<Pixels>) -> App {
    let mut app = App::open(WIDE);
    let placed = |id: &str| agent(id, "one", &json!({}));
    app.tell(vec![placed("a"), placed("b")]);
    app.driver.click(&row("one"));
    app.follow_open("a", Status::Ready, long(20));
    app.driver.resize(window);
    settle(&mut app);
    app
}

fn scroll(app: &mut App, by: f32) {
    let position = app.driver.find(&chat::CHAT).expect("the chat").center();
    app.driver.update(|window, cx| {
        let event = ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(by))),
            ..ScrollEvent::default()
        };
        window.dispatch_event(PlatformInput::Scroll(event), cx);
    });
    settle(app);
}

#[test]
fn an_open_chat_shows_what_the_user_chose() {
    let mut app = App::open_chat(Turn::default());
    let thought = Thought {
        text: "Need to look at it.".into(),
        is_streaming: false,
    };
    show_row(&mut app, Content::Thought(thought));
    let details = chat::details(&chat::call(ROW));
    assert!(!app.is_there(&details));
    let reading = Reading {
        shows: Shows {
            display: Display::Full,
            thoughts: true,
        },
        ..Reading::default()
    };
    app.driver.update(|_, cx| reading.set(cx));
    settle(&mut app);
    assert!(app.is_there(&details));
    app.driver.update(|_, cx| Reading::default().set(cx));
    settle(&mut app);
    assert!(!app.is_there(&details));
}

#[test]
fn who_wants_no_outline_has_none() {
    let mut app = App::open(size(px(1500.), px(800.)));
    app.follow(Told {
        host: Some("host".into()),
        is_connected: true,
        lists_prompts: true,
        directory: directory(vec![agent("a", "one", &json!({}))]),
        ..Told::default()
    });
    app.driver.click(&row("one"));
    app.follow_open("a", Status::Ready, long(3));
    settle(&mut app);
    app.driver.wait(WHILE);
    settle(&mut app);
    let tick = chat::outline_tick(9);
    assert!(app.is_there(&tick));
    let reading = Reading {
        has_outline: false,
        ..Reading::default()
    };
    app.driver.update(|_, cx| reading.set(cx));
    settle(&mut app);
    assert!(!app.is_there(&tick));
}

#[test]
fn a_chat_is_where_the_user_left_it() {
    let mut app = open_long(WIDE);
    scroll(&mut app, 900.);
    let read = (0..20)
        .map(reply)
        .find(|name| app.is_there(name))
        .expect("a reply");
    let before = app.driver.find(&read);
    app.driver.click(&agent_tab("b"));
    settle(&mut app);
    assert!(!app.is_there(&read));
    app.driver.click(&agent_tab("a"));
    settle(&mut app);
    assert_eq!(app.driver.find(&read), before);
}

#[test]
fn a_chat_left_at_its_end_is_at_its_new_end_later() {
    let mut app = open_long(WIDE);
    let end = app
        .driver
        .find(&reply(19))
        .expect("the last reply")
        .bottom();
    app.driver.click(&agent_tab("b"));
    settle(&mut app);
    app.follow_open("a", Status::Ready, long(40));
    app.driver.click(&agent_tab("a"));
    settle(&mut app);
    let last = app
        .driver
        .find(&reply(39))
        .expect("the last reply")
        .bottom();
    assert_eq!(last, end);
    app.follow_open("a", Status::Ready, long(41));
    settle(&mut app);
    let last = app
        .driver
        .find(&reply(40))
        .expect("the last reply")
        .bottom();
    assert_eq!(last, end, "and it follows again");
}

#[test]
fn another_height_of_the_window_does_not_end_the_following() {
    let mut app = open_long(PHONE);
    let end = app
        .driver
        .find(&reply(19))
        .expect("the last reply")
        .bottom();
    app.driver.resize(size(px(390.), px(1124.)));
    settle(&mut app);
    app.driver.resize(PHONE);
    settle(&mut app);
    app.follow_open("a", Status::Ready, long(30));
    settle(&mut app);
    let last = app
        .driver
        .find(&reply(29))
        .expect("the last reply")
        .bottom();
    assert_eq!(last, end);
}
