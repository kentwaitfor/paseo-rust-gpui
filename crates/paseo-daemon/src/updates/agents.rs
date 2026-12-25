//! What happens to agents and their helpers.

use std::sync::OnceLock;

use paseo_core::agents::Reason;
use paseo_core::agents::letters::Sender;
use paseo_core::agents::news::End;
use paseo_core::agents::subagents::Subagent;
use paseo_core::timeline::Item;
use uuid::Uuid;

/// An agent that was archived or deleted.
#[derive(Debug, Clone, PartialEq)]
pub struct Departure {
    pub agent: String,
    pub title: Option<String>,
    pub end: End,
    /// The agent that did it, if it was one.
    pub by: Option<String>,
    /// It was in the middle of something, or messages waited for it.
    pub worked: bool,
    /// The messages that it never got, by their ids.
    pub missed: Vec<(String, Option<Sender>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub agent: String,
    pub workspace: String,
    pub reason: Reason,
    pub text: String,
    pub at: String,
    /// Since when a result waits for the user. It stays the same while they do not look, and then
    /// they hear of it only once.
    pub unread_since: Option<String>,
    /// The connection that notifies the user. The first one that handles the notice decides, and
    /// the others go by that.
    pub notifies: OnceLock<Option<Uuid>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubagentUpdate {
    /// The agent that it helps, and the workspace of that agent.
    pub agent: String,
    pub workspace: Option<String>,
    pub id: String,
    pub news: SubagentNews,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SubagentNews {
    Described(Box<Subagent>),
    /// Something that it said or did.
    Row {
        provider: String,
        item: Item,
        at: String,
        seq: u64,
        epoch: String,
    },
    Removed,
}
