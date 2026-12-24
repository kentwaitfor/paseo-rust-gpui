//! Groups streamed pieces, so that a fast provider does not cause a message for every word.

use std::time::{Duration, Instant};

use super::{Item, append_text, same_text};

/// How long a piece waits for others, and how long it is quiet before one goes out at once.
pub const WINDOW: Duration = Duration::from_millis(60);

/// An item, and the turn it belongs to.
type Piece = (Item, Option<String>);

/// The pieces of one agent that are waiting to go out.
#[derive(Debug, Default)]
pub struct Grouping {
    waiting: Vec<Piece>,
    /// When the first waiting piece came.
    since: Option<Instant>,
    last: Option<Instant>,
}

impl Grouping {
    /// Adds a piece. Returns what has to go out now, in order.
    ///
    /// The first piece after a quiet window goes out at once, so that a reply starts without
    /// delay. A finished tool call does too. Everything else waits for [`Self::due`].
    pub fn add(&mut self, item: Item, turn: Option<String>, now: Instant) -> Vec<Piece> {
        let at_once = match &item {
            Item::AssistantMessage { text, .. } | Item::Reasoning { text } if text.is_empty() => {
                return vec![];
            }
            Item::AssistantMessage { .. } | Item::Reasoning { .. } => false,
            Item::ToolCall(call) => call.status.is_final(),
            // Other items are never held back. What came before them goes first.
            _ => {
                let mut out = self.flush(now);
                out.push((item, turn));
                return out;
            }
        };
        let quiet = self.waiting.is_empty()
            && self
                .last
                .is_none_or(|last| now.duration_since(last) >= WINDOW);
        self.since.get_or_insert(now);
        self.push(item, turn);
        if at_once || quiet {
            self.flush(now)
        } else {
            vec![]
        }
    }

    /// When the waiting pieces have to go out. `None` if nothing waits.
    pub fn due(&self) -> Option<Instant> {
        self.since.map(|since| since + WINDOW)
    }

    /// Takes everything that waits, for example when a turn ends.
    pub fn flush(&mut self, now: Instant) -> Vec<Piece> {
        if !self.waiting.is_empty() {
            self.last = Some(now);
        }
        self.since = None;
        std::mem::take(&mut self.waiting)
    }

    fn push(&mut self, item: Item, turn: Option<String>) {
        if let Item::ToolCall(later) = &item {
            let earlier = self.waiting.iter_mut().find_map(|(item, _)| match item {
                Item::ToolCall(call) if call.call_id == later.call_id => Some(call),
                _ => None,
            });
            if let Some(call) = earlier {
                call.update((**later).clone());
                return;
            }
        }
        match self.waiting.last_mut() {
            Some((last, last_turn)) if *last_turn == turn && same_text(last, &item) => {
                append_text(last, &item);
            }
            _ => self.waiting.push((item, turn)),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::timeline::{ToolCall, ToolStatus};

    fn text(text: &str) -> Item {
        Item::AssistantMessage {
            text: text.into(),
            message_id: Some("m".into()),
        }
    }

    fn tool(status: ToolStatus, detail: &str) -> Item {
        Item::from(ToolCall {
            mcp: None,
            call_id: "c".into(),
            agent_message: None,
            name: "Bash".into(),
            status,
            error: None,
            detail: json!({ "type": detail }),
            metadata: None,
        })
    }

    fn items(pieces: Vec<Piece>) -> Vec<Item> {
        pieces.into_iter().map(|(item, _)| item).collect()
    }

    #[test]
    fn the_first_word_goes_out_at_once_and_the_rest_in_groups() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut grouping = Grouping::default();
        assert_eq!(items(grouping.add(text("a"), None, at(0))), [text("a")]);
        assert_eq!(grouping.due(), None);
        assert_eq!(items(grouping.add(text("b"), None, at(20))), []);
        assert_eq!(items(grouping.add(text("c"), None, at(40))), []);
        assert_eq!(grouping.due(), Some(at(80)));
        assert_eq!(items(grouping.flush(at(80))), [text("bc")]);
        assert_eq!(items(grouping.add(text("d"), None, at(90))), []);
        assert_eq!(grouping.due(), Some(at(150)));
    }

    #[test]
    fn a_finished_tool_call_takes_the_waiting_text_with_it_and_keeps_what_was_known() {
        let now = Instant::now();
        let mut grouping = Grouping::default();
        grouping.add(text("a"), None, now);
        assert_eq!(items(grouping.add(text("b"), None, now)), []);
        assert_eq!(
            items(grouping.add(tool(ToolStatus::Running, "shell"), None, now)),
            []
        );
        let out = items(grouping.add(tool(ToolStatus::Completed, "unknown"), None, now));
        assert_eq!(out, [text("b"), tool(ToolStatus::Completed, "shell")]);
    }

    #[test]
    fn text_of_another_turn_or_message_stays_apart_and_nothing_overtakes_it() {
        let now = Instant::now();
        let mut grouping = Grouping::default();
        grouping.add(text("a"), None, now);
        grouping.add(text("b"), Some("t1".into()), now);
        grouping.add(text("c"), Some("t2".into()), now);
        let error = Item::Error {
            message: "stop".into(),
        };
        let out = items(grouping.add(error.clone(), None, now));
        assert_eq!(out, [text("b"), text("c"), error]);
        assert_eq!(grouping.due(), None);
    }
}
