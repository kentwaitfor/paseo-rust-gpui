//! What a list says about an agent or a workspace in one word.

use super::{Agent, Reason, Status};

/// The most urgent comes first, so the smallest of several agents speaks for their workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Standing {
    NeedsInput,
    Failed,
    Running,
    /// Between turns, while something that it started goes on.
    Waiting,
    /// Finished, and nobody has looked yet.
    Attention,
    Done,
}

impl Agent {
    pub fn standing(&self) -> Standing {
        let reason = self.attention().map(|attention| attention.reason);
        if !self.requests().is_empty() || reason == Some(Reason::Permission) {
            Standing::NeedsInput
        } else if reason == Some(Reason::Error) {
            Standing::Failed
        } else if self.status() == Status::Running {
            Standing::Running
        } else if self.waits_for() > 0 {
            Standing::Waiting
        } else if reason.is_some() {
            Standing::Attention
        } else {
            Standing::Done
        }
    }

    /// The best guess at when the standing began.
    pub fn standing_since(&self) -> &str {
        self.attention()
            .map_or(&self.updated_at, |attention| &attention.since)
    }
}
