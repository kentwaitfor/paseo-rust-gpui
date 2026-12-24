//! What an agent may use without asking a person.

use serde::{Deserialize, Serialize};

/// In the form that Paseo sends and saves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPolicy {
    pub preapproved: Vec<ToolRef>,
    /// What happens to every other request. A person decides if this is not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmatched: Option<Unmatched>,
    /// What the agent is told when a request is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deny_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ToolRef {
    /// One of a tool server.
    Mcp { server: String, tool: String },
    /// One of the provider itself.
    Tool { name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unmatched {
    Ask,
    Deny,
}

impl ToolPolicy {
    /// The approved tools of tool servers, each as its server and its own name.
    pub fn approved_on_servers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.preapproved.iter().filter_map(|tool| match tool {
            ToolRef::Mcp { server, tool } => Some((&**server, &**tool)),
            ToolRef::Tool { .. } => None,
        })
    }
}
