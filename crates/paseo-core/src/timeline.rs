//! What happened in an agent's conversation, in order, and how streamed pieces are grouped.

mod finding;
mod grouping;
mod handing_over;
mod history;
mod limits;
pub mod plain_text;
mod reload;
mod retelling;
mod rewind;
mod shelf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use finding::Finder;
pub use grouping::{Grouping, WINDOW};
pub use handing_over::{Handover, Summary, hand_over};
pub use history::{
    Appended, Entry, History, Metric, Page, Part, Places, Range, Retired, Retirement, epoch_for,
};
pub use reload::Difference;
pub use retelling::{End, activity, items_until, retell, told};
pub use rewind::{Cut, Intent, Verdict};
pub use shelf::{Outline, Shelf, Unsaved};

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
        /// The pictures in it, each as a file on the daemon's machine.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<Value>,
    },
    AssistantMessage {
        text: String,
        #[serde(rename = "messageId", default, skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
    },
    Reasoning {
        text: String,
    },
    ToolCall(Box<ToolCall>),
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

impl From<ToolCall> for Item {
    fn from(call: ToolCall) -> Self {
        Self::ToolCall(Box::new(call))
    }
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

    /// Whether it asks the agent for something, so that a new turn begins with it.
    fn begins_turn(&self) -> bool {
        match self {
            Self::UserMessage { .. } => true,
            Self::ToolCall(call) => DELIVERED.contains(&&*call.name),
            other => other.is_move(),
        }
    }

    /// Whether the agent moved to another provider here.
    pub fn is_move(&self) -> bool {
        self.kind() == "provider_switch"
    }

    /// The text of a message that arrives in pieces.
    pub fn streamed_text(&self) -> Option<&str> {
        match self {
            Self::AssistantMessage { text, .. } | Self::Reasoning { text } => Some(text),
            _ => None,
        }
    }
}

/// Messages that the daemon brought, which Paseo shows as calls of these tools.
const DELIVERED: [&str; 6] = [
    "heartbeat",
    "agent_message",
    "agent_finished",
    "agent_errored",
    "agent_needs_permission",
    "agent_closed",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub text: String,
    /// "pending", "in_progress" or "completed", if the provider says more than `completed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    pub completed: bool,
    /// What to show while the agent works on it, such as "Fixing the test".
    #[serde(
        rename = "activeForm",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub active_form: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    #[serde(rename = "callId")]
    pub call_id: String,
    /// Another agent's message, if that is what this row shows and no provider called a tool.
    #[serde(
        rename = "agentMessage",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_message: Option<Map<String, Value>>,
    pub name: String,
    /// The tool of an MCP server that was called, if it was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<McpTool>,
    pub status: ToolStatus,
    /// Set only when the call failed. Sent as `null` otherwise.
    pub error: Option<Value>,
    /// What the tool did, by kind. `{"type":"unknown",…}` when the provider did not say.
    pub detail: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpTool {
    pub server: String,
    pub tool: String,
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
        if later.mcp.is_some() {
            self.mcp = later.mcp;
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
