//! OpenCode's messages as far as the daemon needs them: the newest ones, without their contents
//! once those are in the conversation.

use std::collections::HashMap;

use super::http::{Api, Failure};
use super::wire::{Kind, Message, Page, Part};

/// How many of the newest messages are read at a time, and how often before all are read.
const TAIL: &str = "25";
const TAIL_PAGES: usize = 8;
/// How many messages are kept at least, and at most.
const KEPT: usize = 32;
const MOST_KEPT: usize = 2048;

/// All messages of a conversation, the oldest first.
pub async fn all(api: &Api, session: &str) -> Result<Vec<Message>, Failure> {
    let mut messages = vec![];
    let mut cursor = None;
    loop {
        let page = page(api, session, cursor.as_deref(), "asc", "100").await?;
        messages.extend(page.data);
        cursor = page.cursor.next;
        if cursor.is_none() {
            return Ok(messages);
        }
    }
}

/// The newest messages, the newest first.
pub async fn newest(api: &Api, session: &str, limit: &str) -> Result<Vec<Message>, Failure> {
    Ok(page(api, session, None, "desc", limit).await?.data)
}

async fn page(
    api: &Api,
    session: &str,
    cursor: Option<&str>,
    order: &str,
    limit: &str,
) -> Result<Page<Message>, Failure> {
    let path = format!("/api/session/{session}/message");
    // OpenCode refuses an order next to a cursor.
    let place = match cursor {
        Some(cursor) => ("cursor", cursor),
        None => ("order", order),
    };
    api.get(&path, &[place, ("limit", limit)]).await
}

/// Reads what is new since `known`. Returns the messages, and where those begin that were read
/// again.
pub async fn sync(
    api: &Api,
    session: &str,
    known: &[Message],
) -> Result<(Vec<Message>, usize), Failure> {
    if known.is_empty() {
        return Ok((all(api, session).await?, 0));
    }
    let places: HashMap<_, _> = known
        .iter()
        .enumerate()
        .map(|(place, message)| (message.id.as_str(), place))
        .collect();
    let mut read = vec![];
    let mut cursor = None;
    for _ in 0..TAIL_PAGES {
        let page = page(api, session, cursor.as_deref(), "desc", TAIL).await?;
        read.extend(page.data);
        cursor = page.cursor.next;
        let oldest = read.last().and_then(|message: &Message| {
            let place = places.get(message.id.as_str());
            place.copied()
        });
        if let Some(place) = oldest {
            let mut messages = known[..place].to_vec();
            messages.extend(read.into_iter().rev());
            return Ok((messages, place));
        }
        if cursor.is_none() {
            read.reverse();
            return Ok((read, 0));
        }
    }
    Ok((all(api, session).await?, 0))
}

/// The messages since the newest one of `known`, and some before it. All of them if none is known.
pub async fn since(api: &Api, session: &str, known: &[String]) -> Result<Vec<Message>, Failure> {
    if known.is_empty() {
        return all(api, session).await;
    }
    let mut read: Vec<Message> = vec![];
    let mut cursor = None;
    for _ in 0..TAIL_PAGES {
        let page = page(api, session, cursor.as_deref(), "desc", TAIL).await?;
        read.extend(page.data);
        cursor = page.cursor.next;
        let found = read.last().is_some_and(|oldest| known.contains(&oldest.id));
        if found || cursor.is_none() {
            read.reverse();
            return Ok(read);
        }
    }
    all(api, session).await
}

/// What is kept until the next look: the last turn, and enough to find the way back.
pub fn keep(messages: &[Message]) -> Vec<Message> {
    let Some((last, before)) = messages.split_last() else {
        return vec![];
    };
    let is_mark = |message: &Message| matches!(message.kind, Kind::Idle { .. });
    let is_input = |message: &Message| matches!(message.kind, Kind::User { .. } | Kind::Synthetic);
    let earlier_mark = before.iter().rposition(is_mark);
    let turn = match is_mark(last) {
        true => Some(earlier_mark.unwrap_or(0)),
        false => earlier_mark.or_else(|| messages.iter().rposition(is_input)),
    };
    let start = messages.len().saturating_sub(KEPT);
    let start = turn.map_or(start, |turn| turn.min(start));
    let start = start.max(messages.len().saturating_sub(MOST_KEPT));
    messages[start..].iter().map(without_contents).collect()
}

/// Whether nothing in this answer can change any more.
pub fn is_settled(message: &Message) -> bool {
    let Kind::Assistant(answer) = &message.kind else {
        return false;
    };
    let over = |part: &Part| match part {
        Part::Tool(tool) => tool.state.status.is_over(),
        _ => true,
    };
    message.time.completed.is_some() && answer.content.iter().all(over)
}

fn without_contents(message: &Message) -> Message {
    let mut message = message.clone();
    let settled = is_settled(&message);
    match &mut message.kind {
        Kind::User { text, metadata } => {
            text.clear();
            metadata.clear();
        }
        Kind::Assistant(answer) if settled => {
            answer.content.retain(|part| matches!(part, Part::Tool(_)));
            for part in &mut answer.content {
                if let Part::Tool(tool) = part {
                    tool.state.input = serde_json::Value::Null;
                    tool.state.content.clear();
                    tool.state.metadata = None;
                    tool.state.error = None;
                }
            }
        }
        _ => {}
    }
    message
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::extract::Query;
    use axum::routing::get;
    use serde_json::{Value, json};

    use super::*;

    fn user(id: usize) -> Value {
        json!({ "id": format!("m{id}"), "type": "user", "text": "Hi", "time": { "created": id } })
    }

    fn idle(id: &str) -> Value {
        json!({ "id": id, "type": "idle", "outcome": "succeeded", "time": { "created": 1 } })
    }

    fn read(all: Vec<Value>) -> Vec<Message> {
        serde_json::from_value(all.into()).unwrap()
    }

    /// A server with `count` messages that gives two at a time.
    async fn serve(count: usize) -> Api {
        let answer = move |Query(query): Query<HashMap<String, String>>| async move {
            let (down, from) = match query.get("cursor") {
                Some(cursor) => {
                    assert!(!query.contains_key("order"));
                    let (order, from) = cursor.split_once(' ').unwrap();
                    (order == "desc", from.parse().unwrap())
                }
                None => (query["order"] == "desc", 0),
            };
            let place = |at: usize| if down { count - 1 - at } else { at };
            let data: Vec<_> = (from..count.min(from + 2))
                .map(|at| user(place(at)))
                .collect();
            let order = if down { "desc" } else { "asc" };
            let next = (from + 2 < count).then(|| format!("{order} {}", from + 2));
            axum::Json(json!({ "data": data, "cursor": { "next": next } }))
        };
        let router = Router::new().route("/api/session/s/message", get(answer));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, router).await });
        Api::new(port, "secret")
    }

    fn ids(messages: &[Message]) -> Vec<&str> {
        messages.iter().map(|message| message.id.as_str()).collect()
    }

    #[tokio::test]
    async fn only_the_new_messages_are_read_again() {
        let api = serve(5).await;
        let (first, from) = sync(&api, "s", &[]).await.unwrap();
        assert_eq!((ids(&first), from), (vec!["m0", "m1", "m2", "m3", "m4"], 0));
        let known = read(vec![user(0), user(1), user(2)]);
        let (again, from) = sync(&api, "s", &known).await.unwrap();
        assert_eq!((ids(&again), from), (vec!["m0", "m1", "m2", "m3", "m4"], 1));
    }

    #[tokio::test]
    async fn a_conversation_that_lost_the_known_messages_is_read_as_a_whole() {
        let gone = read(vec![user(70)]);
        let few = serve(5).await;
        let (messages, from) = sync(&few, "s", &gone).await.unwrap();
        assert_eq!((messages.len(), from), (5, 0));
        let many = serve(40).await;
        let (messages, from) = sync(&many, "s", &gone).await.unwrap();
        assert_eq!((messages.len(), from, &*messages[0].id), (40, 0, "m0"));
    }

    #[test]
    fn the_last_turn_is_kept_whole() {
        let mut all = vec![user(0), idle("first")];
        all.extend((1..50).map(user));
        all.push(idle("second"));
        let kept = keep(&read(all.clone()));
        assert_eq!((kept.len(), &*kept[0].id), (51, "first"));
        assert!(matches!(&kept[1].kind, Kind::User { text, .. } if text.is_empty()));
        all.push(user(60));
        let kept = keep(&read(all));
        assert_eq!((kept.len(), &*kept[0].id), (KEPT, "m20"));
        assert!(keep(&[]).is_empty());
    }
}
