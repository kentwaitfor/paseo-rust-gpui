//! What happened in an agent's conversation, in order, and how streamed pieces are grouped.

mod grouping;
mod history;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use grouping::{Grouping, WINDOW};
pub use history::{Appended, Entry, History, Metric, Page, Part, Range};

/// One thing in a conversation, in the form that Paseo saves and sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Item {
    UserMessage {
        text: String,
        #[serde(rename = "messageId", default, skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
        #[serde(
            rename = "clientMessageId",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        client_message_id: Option<String>,
    },
    AssistantMessage {
        text: String,
        #[serde(rename = "messageId", default, skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
    },
    Reasoning {
        text: String,
    },
    ToolCall(ToolCall),
    Todo {
        items: Vec<Task>,
    },
    Error {
        message: String,
    },
    /// A kind that this daemon does not make itself, kept as it was saved.
    #[serde(untagged)]
    Other(Map<String, Value>),
}

impl Item {
    /// The name of its kind.
    pub fn kind(&self) -> &str {
        match self {
            Self::UserMessage { .. } => "user_message",
            Self::AssistantMessage { .. } => "assistant_message",
            Self::Reasoning { .. } => "reasoning",
            Self::ToolCall(_) => "tool_call",
            Self::Todo { .. } => "todo",
            Self::Error { .. } => "error",
            Self::Other(fields) => fields
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        }
    }

    /// The text of a message that arrives in pieces.
    pub fn streamed_text(&self) -> Option<&str> {
        match self {
            Self::AssistantMessage { text, .. } | Self::Reasoning { text } => Some(text),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub text: String,
    pub completed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    #[serde(rename = "callId")]
    pub call_id: String,
    pub name: String,
    pub status: ToolStatus,
    /// Set only when the call failed. Sent as `null` otherwise.
    pub error: Option<Value>,
    /// What the tool did, by kind. `{"type":"unknown",…}` when the provider did not say.
    pub detail: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Running,
    Completed,
    Failed,
    Canceled,
}

impl ToolStatus {
    pub fn is_final(self) -> bool {
        self != Self::Running
    }
}

impl ToolCall {
    /// Takes over a later update of the same call. An update that knows less erases nothing.
    fn update(&mut self, later: ToolCall) {
        let unknown = |detail: &Value| detail["type"] == "unknown";
        if !unknown(&later.detail) || unknown(&self.detail) {
            self.detail = later.detail;
        }
        if let Some(later) = later.metadata {
            self.metadata.get_or_insert_default().extend(later);
        }
        self.error = match later.status {
            ToolStatus::Completed | ToolStatus::Canceled => None,
            ToolStatus::Failed | ToolStatus::Running => later.error,
        };
        self.name = later.name;
        self.status = later.status;
    }
}

/// Whether two pieces of text belong to one message.
fn same_text(first: &Item, second: &Item) -> bool {
    match (first, second) {
        (
            Item::AssistantMessage {
                message_id: first, ..
            },
            Item::AssistantMessage {
                message_id: second, ..
            },
        ) => first == second,
        (Item::Reasoning { .. }, Item::Reasoning { .. }) => true,
        _ => false,
    }
}

fn append_text(item: &mut Item, later: &Item) {
    if let (
        Item::AssistantMessage { text, .. } | Item::Reasoning { text },
        Item::AssistantMessage { text: later, .. } | Item::Reasoning { text: later },
    ) = (item, later)
    {
        text.push_str(later);
    }
}
