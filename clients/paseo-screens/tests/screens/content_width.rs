//! How wide a chat and its box get.

use super::*;

use paseo_client::chat::{Content, Reply};
use paseo_ui::theme::{FontSizes, set_content_width, set_font_sizes};

use super::rewind::{FRAME, ROW, said};

/// The sidebar is 320 wide, the rest belongs to the chat.
const SIDEBAR: Pixels = px(320.);

fn open(chat: f32, has_outline: bool) -> App {
    let mut app = App::open(size(SIDEBAR + px(chat), px(1080.)));
    app.follow(Told {
        host: Some("host".into()),
        is_connected: true,
        lists_prompts: has_outline,
        directory: directory(vec![agent("a", "one", &json!({}))]),
        ..Told::default()
    });
    app.driver.click(&row("one"));
    let mut open = OpenChat::default();
    let reply = Reply {
        text: "A long paragraph with many words. ".repeat(100),
        message_id: None,
    };
    open.is_synced = true;
    open.chat.rows.settled = [Arc::new(said(Content::Reply(reply)))]
        .into_iter()
        .collect();
    app.follow_open("a", Status::Ready, open);
    app
}

fn choose(app: &mut App, most: Option<f32>) {
    app.driver
        .update(|_, cx| set_content_width(most.map(px), cx));
}

/// Where the reply and the box begin and how wide they are, from the left of the chat. Both are the same but for the
/// space beside a row.
fn column(app: &mut App) -> (Pixels, Pixels) {
    for _ in 0..3 {
        app.driver.wait(FRAME);
    }
    let own = app.driver.find(&composer::BOX).expect("the box");
    let reply = app.driver.find(&chat::reply(ROW)).expect("the reply");
    assert_eq!(reply.left() - px(8.), own.left());
    assert_eq!(reply.right() + px(8.), own.right());
    (own.left() - SIDEBAR, own.size.width)
}

#[test]
fn the_chat_and_its_box_get_as_wide_as_chosen() {
    let mut app = open(2240., false);
    assert_eq!(column(&mut app), (px(710.), px(820.)));
    choose(&mut app, Some(1200.));
    assert_eq!(column(&mut app), (px(520.), px(1200.)));
    choose(&mut app, None);
    assert_eq!(column(&mut app), (px(16.), px(2208.)));
    choose(&mut app, Some(820.));
    assert_eq!(column(&mut app), (px(710.), px(820.)));
}

#[test]
fn a_column_of_any_width_stays_clear_of_the_outline() {
    let mut app = open(2240., true);
    choose(&mut app, None);
    assert_eq!(column(&mut app), (px(60.), px(2164.)));
    app.driver.resize(size(SIDEBAR + px(1120.), px(900.)));
    choose(&mut app, Some(1200.));
    assert_eq!(column(&mut app), (px(60.), px(1044.)));
    app.driver.resize(size(SIDEBAR + px(930.), px(900.)));
    choose(&mut app, Some(820.));
    assert_eq!(column(&mut app), (px(60.), px(820.)));
}

#[test]
fn an_open_chat_gets_the_chosen_size_of_its_text() {
    let mut app = open(1120., false);
    column(&mut app);
    let height = |app: &mut App| {
        let reply = app.driver.find(&chat::reply(ROW));
        reply.expect("the reply").size.height
    };
    let before = height(&mut app);
    app.driver
        .update(|_, cx| set_font_sizes(FontSizes::new(14, 21, 12), cx));
    column(&mut app);
    let large = height(&mut app);
    // The lines are higher, and there are more of them.
    assert!(large > before * 1.4, "{before} {large}");
    app.driver
        .update(|_, cx| set_font_sizes(FontSizes::new(14, 15, 12), cx));
    column(&mut app);
    assert_eq!(height(&mut app), before);
}
