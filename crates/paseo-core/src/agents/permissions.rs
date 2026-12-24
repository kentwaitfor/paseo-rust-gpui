//! Questions that an agent asks before it goes on.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::timeline::McpTool;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RequestKind {
    Tool,
    Plan,
    Question,
    Mode,
    Other,
}

/// Something the agent may only do, or can only know, once the user answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub id: String,
    pub provider: String,
    pub name: String,
    /// The tool of an MCP server that it is about, if it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<McpTool>,
    pub kind: RequestKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Map<String, Value>>,
    /// The tool call it is about, in the form that a conversation shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestions: Option<Vec<Map<String, Value>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<Action>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
}

/// A button for the user, beside the usual two.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub label: String,
    /// "allow" or "deny".
    pub behavior: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "behavior",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum Answer {
    Allow {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selected_action_id: Option<String>,
        /// The input with the user's changes, or with their answers to questions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        updated_input: Option<Map<String, Value>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        updated_permissions: Option<Vec<Map<String, Value>>>,
    },
    Deny {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selected_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interrupt: Option<bool>,
    },
}

impl Answer {
    /// The answer when nobody can give one any more.
    pub fn too_late(why: &str) -> Self {
        Self::Deny {
            selected_action_id: None,
            message: Some(why.into()),
            interrupt: None,
        }
    }
}
