//! Servers with more tools, which the user gives to one agent.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Each with its name. They can hold keys, so clients never get them back.
pub type ToolServers = BTreeMap<String, ToolServer>;

/// A server that speaks the Model Context Protocol, in the form that Paseo sends and saves.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ToolServer {
    /// A program that is started for the agent.
    Stdio {
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        env: Option<BTreeMap<String, String>>,
        /// The tools are there from the start, and not only when the agent looks for them.
        #[serde(
            rename = "alwaysLoad",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        always_load: Option<bool>,
    },
    Http(RemoteServer),
    /// An older way to talk to a server on the web.
    Sse(RemoteServer),
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteServer {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<BTreeMap<String, String>>,
    /// See [`ToolServer::Stdio`].
    #[serde(
        rename = "alwaysLoad",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub always_load: Option<bool>,
}

/// Leaves the keys out, so that they never reach a log.
impl fmt::Debug for ToolServer {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(match self {
            Self::Stdio { .. } => "Stdio",
            Self::Http(_) => "Http",
            Self::Sse(_) => "Sse",
        })
    }
}
