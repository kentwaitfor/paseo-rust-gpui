//! What happens in terminals.

use std::sync::OnceLock;

use paseo_terminals::{Attention, Opened};
use uuid::Uuid;

/// A program in a terminal wants the user.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalNotice {
    pub terminal: Opened,
    pub reason: Attention,
    /// The connection that notifies the user, as for an agent.
    pub notifies: OnceLock<Option<Uuid>>,
}
