//! What Codex says and thinks. It arrives in pieces first, and then as a whole.

use std::collections::HashMap;

use paseo_core::timeline::{Item, ToolCall, ToolStatus};
use serde_json::{Value, json};

use super::questions;

#[derive(Default)]
pub struct Texts {
    /// The text of each message and thought that arrived in pieces.
    streamed: HashMap<String, String>,
    /// What to show if the finished text does not begin with its pieces: the pieces once more, or
    /// else the finished text.
    pieces_win: bool,
}

impl Texts {
    /// In what a helper says, Paseo repeats the pieces.
    pub fn of_helpers() -> Self {
        Self {
            pieces_win: true,
            ..Self::default()
        }
    }

    /// The next row for a piece, if there is one yet.
    pub fn piece(&mut self, method: &str, params: &Value) -> Option<Item> {
        let (id, delta) = (params["itemId"].as_str()?, params["delta"].as_str()?);
        let streamed = self.streamed.entry(id.into()).or_default();
        let is_message = method == "item/agentMessage/delta";
        let held = is_message && streamed.trim().is_empty();
        streamed.push_str(delta);
        if !is_message {
            let text = delta.into();
            return Some(Item::Reasoning { text });
        }
        // A message must not begin with an empty bubble.
        let text = if held { streamed.clone() } else { delta.into() };
        (!text.trim().is_empty() || !held).then(|| Item::AssistantMessage {
            text,
            message_id: Some(id.into()),
        })
    }

    /// `None` if the finished item is no text. Otherwise the row for what did not arrive in pieces,
    /// if anything is left.
    pub fn finished(&mut self, item: &Value) -> Option<Option<Item>> {
        let id = item["id"].as_str()?;
        match item["type"].as_str()? {
            "agentMessage" => {
                if let Some(asks) = questions::row(item) {
                    return Some(Some(asks));
                }
                let whole = item["text"].as_str().unwrap_or_default();
                let streamed = self.streamed.remove(id).unwrap_or_default();
                let streamed = Some(&*streamed).filter(|text| !text.trim().is_empty());
                let text = self.missing(whole, streamed.unwrap_or_default());
                Some(text.map(|text| Item::AssistantMessage {
                    text,
                    message_id: Some(id.into()),
                }))
            }
            "reasoning" => {
                let lines = |name: &str| {
                    let lines = item[name].as_array().into_iter().flatten();
                    let lines: Vec<_> = lines.filter_map(Value::as_str).collect();
                    lines.join("\n")
                };
                let summary = Some(lines("summary")).filter(|text| !text.is_empty());
                let whole = summary.unwrap_or_else(|| lines("content"));
                let streamed = self.streamed.remove(id).unwrap_or_default();
                let text = self.missing(&whole, &streamed);
                (!whole.is_empty()).then(|| text.map(|text| Item::Reasoning { text }))
            }
            "plan" => {
                let text = item["text"].as_str().unwrap_or_default().trim();
                (!text.is_empty()).then(|| {
                    Some(Item::from(ToolCall {
                        call_id: id.into(),
                        agent_message: None,
                        name: "plan".into(),
                        mcp: None,
                        status: ToolStatus::Completed,
                        error: None,
                        detail: json!({ "type": "plan", "text": text }),
                        metadata: None,
                    }))
                })
            }
            _ => None,
        }
    }

    /// What the finished text has that did not arrive in pieces.
    fn missing(&self, whole: &str, streamed: &str) -> Option<String> {
        let rest = match whole.strip_prefix(streamed) {
            Some(rest) => rest,
            None if self.pieces_win => streamed,
            None => whole,
        };
        (!rest.is_empty()).then(|| rest.to_owned())
    }

    pub fn forget(&mut self) {
        self.streamed.clear();
    }
}

pub fn compaction(started: bool) -> Item {
    compaction_for(started, false)
}

/// `by_user` tells that the user asked for it.
pub fn compaction_for(started: bool, by_user: bool) -> Item {
    let status = if started { "loading" } else { "completed" };
    let trigger = by_user.then_some(("trigger", "manual"));
    let fields = [("type", "compaction"), ("status", status)];
    let fields = fields.into_iter().chain(trigger);
    let fields = fields.map(|(name, value)| (name.to_owned(), value.into()));
    Item::Other(fields.collect())
}
