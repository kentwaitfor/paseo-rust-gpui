//! What happens in terminals.

use std::sync::OnceLock;

use paseo_terminals::{Attention, Opened};

use super::Told;

/// A program in a terminal wants the user.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalNotice {
    pub terminal: Opened,
    pub reason: Attention,
    /// Who tells the user, as for an agent.
    pub told: OnceLock<Told>,
}

impl TerminalNotice {
    pub fn title(&self) -> &'static str {
        match self.reason {
            Attention::Finished => "Terminal finished",
            Attention::NeedsInput => "Terminal needs input",
        }
    }
}
