//! The outline beside a chat.

use std::sync::Arc;

use gpui::{px, size};
use paseo_chat_view::names as chat;
use paseo_client::chat::{Content, Coverage, Prompt};
use paseo_client::chats::{Load, OpenChat, Status};
use paseo_client::questions::Failure;
use paseo_screens::Told;
use serde_json::json;

use super::rewind::{FRAME, said};
use super::{App, WHILE, agent, directory, row};

#[test]
fn an_old_prompt_is_loaded_from_the_outline() {
    let mut app = App::open(size(px(1500.), px(800.)));
    app.follow(Told {
        host: Some("host".into()),
        is_connected: true,
        lists_prompts: true,
        directory: directory(vec![agent("a", "one", &json!({}))]),
        ..Told::default()
    });
    app.driver.click(&row("one"));
    let open = |jumps: u64, jump: Load| {
        let mut open = OpenChat::default();
        let prompt = Prompt {
            text: "Before".into(),
            ..Prompt::default()
        };
        open.is_synced = true;
        open.chat.coverage = Some(Coverage {
            epoch: "epoch".into(),
            start: 1,
            end: 1,
            segment: None,
            islands: vec![],
        });
        open.chat.rows.settled = [Arc::new(said(Content::Prompt(prompt)))]
            .into_iter()
            .collect();
        (open.ended_jumps, open.jump) = (jumps, jump);
        open
    };
    app.follow_open("a", Status::Ready, open(0, Load::Idle));
    app.driver.wait(FRAME);
    app.driver.wait(FRAME);
    assert!(app.asked.take().contains(&"prompts of a".into()));
    app.driver.wait(WHILE);
    app.driver.wait(FRAME);
    app.driver.click(&chat::outline_tick(9));
    assert_eq!(app.asked.take(), ["jump a to 9"]);
    let failure = Load::Failed(Failure::TimedOut("Too late".into()));
    app.follow_open("a", Status::Ready, open(1, failure));
    assert_eq!(app.said(), "Couldn't load agent history");
}
