//! What happens in conversations.

use paseo_core::agents::{Answer, Outcome, Request};
use paseo_core::timeline::{Item, Metric, Retirement};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub struct Retired {
    pub agent: String,
    pub epoch: String,
    /// How often this happened in the conversation so far.
    pub count: usize,
    pub retirement: Retirement,
    /// The connection that asked for it.
    pub by: Option<Uuid>,
}

/// Something new in an agent's conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct Stream {
    pub agent: String,
    pub provider: String,
    /// Rows that the daemon adds itself belong to no turn.
    pub turn: Option<String>,
    pub at: String,
    pub news: News,
}

#[derive(Debug, Clone, PartialEq)]
pub enum News {
    Started,
    /// The provider can go back to the conversation from now on, under this name.
    Saved(String),
    Row {
        item: Item,
        seq: u64,
        epoch: String,
        /// How often the user went back before this row.
        retirements: usize,
    },
    Ended {
        outcome: Outcome,
        metrics: Vec<Metric>,
        /// Another turn follows at once.
        next_turn: bool,
    },
    Asked(Box<Request>),
    Answered {
        request: String,
        answer: Answer,
    },
}
