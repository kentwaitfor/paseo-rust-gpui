//! A made-up chat, for the tests and the pictures.

use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use paseo_chat_view::Feed;
use paseo_client::chat::{Content, Coverage, Position, Prompt, Reply, Row, Time};
use paseo_client::chats::{Activity, OpenChat};
use paseo_client::directory::OpenTurn;

/// So many milliseconds after the start of 1970, in a place without a time zone of its own.
pub fn at(millis: i64) -> Zoned {
    let time = Timestamp::from_millisecond(millis).expect("a time that there is");
    time.to_zoned(TimeZone::UTC)
}

const EPOCH: &str = "epoch";

fn row(at: i64, turn: i64, content: Content) -> Row {
    Row {
        id: format!("row-{at}"),
        position: Some(Position {
            epoch: EPOCH.into(),
            start: at,
            seq: at,
        }),
        turn: Some(format!("turn-{turn}")),
        time: Time(at * 1000),
        metrics: vec![],
        content,
    }
}

pub fn prompt(at: i64, turn: i64, text: &str) -> Row {
    let prompt = Prompt {
        text: text.into(),
        message_id: Some(format!("message-{at}")),
        ..Prompt::default()
    };
    row(at, turn, Content::Prompt(prompt))
}

pub fn reply(at: i64, turn: i64, text: &str) -> Row {
    let reply = Reply {
        text: text.into(),
        message_id: Some(format!("message-{at}")),
    };
    row(at, turn, Content::Reply(reply))
}

/// Turns of a prompt and a reply each. The rows count from twice the first turn.
pub fn turns(turns: std::ops::Range<i64>) -> Vec<Row> {
    let turn = |turn| {
        let question = prompt(turn * 2, turn, &format!("Question {turn}"));
        let answer = format!("Answer {turn}, which is a sentence of some length. ").repeat(6);
        [question, reply(turn * 2 + 1, turn, &answer)]
    };
    turns.flat_map(turn).collect()
}

pub fn feed(rows: Vec<Row>) -> Feed {
    let start = |row: Option<&Row>| {
        row.and_then(|row| row.position.as_ref())
            .map_or(0, |at| at.start)
    };
    let mut open = OpenChat::default();
    let coverage = Coverage {
        epoch: EPOCH.into(),
        start: start(rows.first()),
        end: start(rows.last()),
        segment: None,
        islands: vec![],
    };
    open.chat.coverage = Some(coverage);
    open.chat.rows.settled = rows.into_iter().map(Arc::new).collect();
    open.is_synced = true;
    Feed {
        open: Arc::new(open),
        activity: Activity::default(),
        waits_for_permission: false,
    }
}

/// The same while the last turn goes on.
pub fn working(mut feed: Feed, turn: i64, since: Duration) -> Feed {
    let since = i64::try_from(since.as_millis()).expect("not so long");
    feed.activity = Activity {
        is_working: true,
        is_stopping: false,
        turn: Some(OpenTurn {
            id: Some(format!("turn-{turn}")),
            started: Some(Time(since)),
        }),
    };
    feed
}

pub fn change(feed: &Feed, change: impl FnOnce(&mut OpenChat)) -> Feed {
    let mut feed = feed.clone();
    change(Arc::make_mut(&mut feed.open));
    feed
}
