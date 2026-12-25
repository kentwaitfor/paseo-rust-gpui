//! How a workspace is, in one word.

use paseo_client::directory::{Agent, Turn};
use paseo_client::terminals::Mark;
use paseo_protocol::{
    AgentSnapshotPayloadAttentionReason as Reason, CreationSnapshotWorkspaceStatus as Said,
};

/// In the order in which groups of them are listed: what waits for the user comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    NeedsInput,
    Failed,
    /// Something is there to look at.
    Attention,
    Running,
    /// No turn runs, but something that an agent started does.
    Waiting,
    Done,
}

impl State {
    pub const ALL: [Self; 6] = [
        Self::NeedsInput,
        Self::Failed,
        Self::Attention,
        Self::Running,
        Self::Waiting,
        Self::Done,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::NeedsInput => "Needs input",
            Self::Failed => "Failed",
            Self::Attention => "Ready to review",
            Self::Running => "Working",
            Self::Waiting => "Waiting",
            Self::Done => "Done",
        }
    }

    /// The daemon's word for it.
    pub const fn word(self) -> &'static str {
        match self {
            Self::NeedsInput => "needs_input",
            Self::Failed => "failed",
            Self::Attention => "attention",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Done => "done",
        }
    }

    /// Where several count as one, the lowest wins. Work goes before what is there to look at, so
    /// that it stays to see that something works.
    pub(crate) const fn urgency(self) -> u8 {
        match self {
            Self::NeedsInput => 0,
            Self::Failed => 1,
            Self::Running => 2,
            Self::Waiting => 3,
            Self::Attention => 4,
            Self::Done => 5,
        }
    }

    pub(crate) fn most_urgent(states: impl Iterator<Item = Self>) -> Self {
        states
            .min_by_key(|state| state.urgency())
            .unwrap_or(Self::Done)
    }

    /// How one agent is.
    pub fn of(agent: &Agent) -> Self {
        let said = &agent.said;
        let reason = said.attention_reason.as_ref().and_then(Option::as_ref);
        let wants_attention = said.requires_attention == Some(true);
        let waits_for = said.waiting_on.unwrap_or_else(|| {
            let work = said.background_work.as_ref();
            work.map_or(0, |work| work.running_count.unwrap_or(work.count))
        });
        if !said.pending_permissions.is_empty() || reason == Some(&Reason::Permission) {
            Self::NeedsInput
        } else if wants_attention && reason == Some(&Reason::Error) {
            Self::Failed
        } else if !matches!(agent.turn, Turn::Idle { .. }) {
            Self::Running
        } else if waits_for > 0 {
            Self::Waiting
        } else if wants_attention {
            Self::Attention
        } else {
            Self::Done
        }
    }
}

impl From<&Said> for State {
    fn from(said: &Said) -> Self {
        match said {
            Said::NeedsInput => Self::NeedsInput,
            Said::Failed => Self::Failed,
            Said::Running => Self::Running,
            Said::Waiting => Self::Waiting,
            Said::Attention => Self::Attention,
            Said::Done => Self::Done,
        }
    }
}

impl From<Mark> for State {
    fn from(mark: Mark) -> Self {
        match mark {
            Mark::NeedsInput => Self::NeedsInput,
            Mark::Finished => Self::Attention,
            Mark::Working => Self::Running,
        }
    }
}
