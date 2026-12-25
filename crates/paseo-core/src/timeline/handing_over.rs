//! What the next provider hears about a conversation that moves to it.

use std::fmt::Write;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::retelling::{LEFT_OUT, LIMIT, LONGEST_NAME, all_parts, fit, length, parts, start};
use super::{Entry, History, Item, Part};

/// How many of the last entries are told.
const LATEST: usize = 80;

/// How much of a conversation the next provider got.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub included_items: usize,
    pub truncated: bool,
    pub char_count: usize,
    pub budget_chars: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omitted_reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handover {
    /// `None` if nothing was said yet.
    pub text: Option<String>,
    pub summary: Summary,
}

impl Handover {
    /// The text in the form of something that a user attached.
    pub fn attached(self) -> Option<Value> {
        let text = self.text?;
        Some(json!({
            "type": "text",
            "mimeType": "text/plain",
            "contextKind": "chat_history",
            "title": "Chat history",
            "text": text,
        }))
    }
}

/// Tells the conversation up to now to the provider `to`, or what came before the last move if
/// the agent is with that provider already.
pub fn hand_over(
    history: &History,
    from: &str,
    to: &str,
    title: Option<&str>,
    folder: &str,
) -> Handover {
    let last = history.entries().iter().rfind(|entry| entry.item.is_move());
    let moved = last.filter(|entry| entry.provider == to && from == to);
    let from = match moved.map(|entry| &entry.item) {
        Some(Item::Other(fields)) => fields.get("fromProvider").and_then(Value::as_str),
        _ => None,
    }
    .unwrap_or(from);
    let part = moved.map_or(Part::Latest, |entry| Part::Before(entry.seq_start));
    let page = history.page(part, LATEST, true);
    let first = page.entries.len().saturating_sub(LATEST);
    let more = page.has_older || first > 0;
    let told: Vec<_> = page.entries[first..]
        .iter()
        .copied()
        .flat_map(told)
        .collect();

    let mut text = format!(
        "<chat-history-summary>\nChat history from this Paseo conversation before switching from \
         {from} to {to}."
    );
    for (label, name) in [("Conversation", title), ("Directory", Some(folder))] {
        if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
            // Writing to a string cannot fail.
            let _ = write!(text, "\n{label}: {}", start(name, LONGEST_NAME));
        }
    }
    text.push_str("\n\n");
    let end = "\n</chat-history-summary>";
    let mut summary = Summary {
        budget_chars: LIMIT,
        ..Summary::default()
    };
    if told.is_empty() && !more {
        return Handover {
            text: None,
            summary,
        };
    }
    if more {
        summary.omitted_reasons.push("tail_window_limit".into());
    }
    if told.is_empty() {
        text.push_str(LEFT_OUT.trim_end());
    } else {
        let room = LIMIT.saturating_sub(length(&text) + length(end));
        let fitted = fit(&told, room, more);
        text.push_str(&fitted.text);
        summary.included_items = fitted.count;
        if fitted.cut {
            summary.omitted_reasons.push("char_budget".into());
        }
    }
    text.push_str(end);
    summary.truncated = !summary.omitted_reasons.is_empty();
    summary.char_count = length(&text);
    Handover {
        text: Some(text),
        summary,
    }
}

fn told(entry: &Entry) -> Vec<String> {
    if entry.item.is_move() {
        all_parts(&entry.item)
    } else {
        parts(&entry.item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(text: &str) -> Item {
        Item::UserMessage {
            text: text.into(),
            message_id: None,
            client_message_id: None,
            images: vec![],
        }
    }

    fn moved(from: &str, to: &str) -> Item {
        let item = json!({ "type": "provider_switch", "fromProvider": from, "toProvider": to });
        serde_json::from_value(item).unwrap()
    }

    #[test]
    fn a_new_provider_hears_what_was_said_before_it() {
        let mut history = History::new("e".into());
        let nothing = hand_over(&history, "a", "b", None, "/top");
        assert_eq!((&nothing.text, nothing.summary.char_count), (&None, 0));

        history.append("a", asked("hello"), None, "1");
        let text = "<chat-history-summary>\nChat history from this Paseo conversation before \
                    switching from a to b.\nConversation: Greeting\nDirectory: /top\n\n\
                    [User] hello\n</chat-history-summary>";
        let first = hand_over(&history, "a", "b", Some(" Greeting "), "/top");
        assert_eq!(first.text.as_deref(), Some(text));
        assert_eq!(first.summary.char_count, text.len());
        assert_eq!(
            (first.summary.included_items, first.summary.truncated),
            (1, false)
        );

        // It is the same when it is told again after the move.
        history.append("b", moved("a", "b"), None, "2");
        let again = hand_over(&history, "b", "b", Some("Greeting"), "/top");
        assert_eq!(again, first);
        let next = hand_over(&history, "b", "c", None, "/top").text.unwrap();
        assert!(
            next.contains("[User] hello\n[Switched provider: a -> b]\n<"),
            "{next}"
        );
    }

    #[test]
    fn only_the_end_of_a_long_conversation_is_told() {
        let mut history = History::new("e".into());
        for number in 0..100 {
            history.append("a", asked(&format!("m{number}")), None, "1");
        }
        let told = hand_over(&history, "a", "b", None, "");
        let text = told.text.unwrap();
        assert!(
            text.contains("\n\n[Earlier chat history omitted]\n[User] m20\n"),
            "{text}"
        );
        assert_eq!(told.summary.included_items, LATEST);
        assert_eq!(told.summary.omitted_reasons, ["tail_window_limit"]);

        history.append("a", asked(&"x".repeat(LIMIT)), None, "2");
        let told = hand_over(&history, "a", "b", None, "");
        assert_eq!(
            (told.summary.char_count, told.summary.included_items),
            (LIMIT, 1)
        );
        assert_eq!(
            told.summary.omitted_reasons,
            ["tail_window_limit", "char_budget"]
        );
    }

    #[test]
    fn a_provider_is_new_until_it_took_a_message() {
        let mut history = History::new("e".into());
        history.append("a", asked("x"), None, "1");
        assert!(!history.is_new_to_provider() && !history.is_segment_empty());
        history.append("b", moved("a", "b"), None, "2");
        assert_eq!(history.segment_start(), 2);
        assert!(history.is_new_to_provider() && history.is_segment_empty());
        history.append("b", asked("y"), Some("t"), "3");
        assert!(!history.is_new_to_provider());
        assert_eq!(history.reject("t").len(), 1);
        assert!(history.is_new_to_provider() && !history.is_segment_empty());
        let entries = history.entries().to_vec();
        let restored = History::restore("e".into(), entries, 4, Default::default());
        assert_eq!(restored, history);
    }
}
