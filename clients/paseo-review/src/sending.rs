//! Whether the comments can go to an agent, and what the button for that says.

use paseo_protocol::ReviewAttachment;

use crate::comment::Comment;

/// What the agent is told with the comments.
pub const PROMPT: &str = "Please address this code review.";
const FAILED: &str = "Failed to send feedback. Try again.";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    /// This many comments are on their way.
    Sending(usize),
    /// Why the agent did not get them.
    Failed(String),
}

impl Phase {
    /// `message` is what is known about it.
    pub fn failed(message: Option<String>) -> Self {
        Self::Failed(message.unwrap_or_else(|| FAILED.to_owned()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hindrance {
    NoAgent,
    Offline,
    /// The lines of all comments are gone.
    NoLine,
}

impl Hindrance {
    pub const fn message(self) -> &'static str {
        match self {
            Self::NoAgent => "Open an agent tab in this workspace to send feedback.",
            Self::Offline => "Connect to the host to send feedback.",
            Self::NoLine => "Saved comments no longer match this diff.",
        }
    }
}

/// What sending depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Circumstances {
    /// All comments, also those without a line.
    pub comments: usize,
    /// Those that an agent would get.
    pub sendable: usize,
    pub agents: usize,
    pub is_offline: bool,
}

/// The button, with what is said above it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sending {
    /// It is there as long as there are comments. What failed before is still said then.
    pub has_button: bool,
    pub label: String,
    pub can_send: bool,
    /// What is said above the button.
    pub notice: Option<String>,
    pub has_failed: bool,
}

impl Sending {
    pub fn new(phase: &Phase, now: Circumstances) -> Option<Self> {
        let hindrance = if now.agents == 0 {
            Some(Hindrance::NoAgent)
        } else if now.is_offline {
            Some(Hindrance::Offline)
        } else {
            (now.sendable == 0).then_some(Hindrance::NoLine)
        };
        let failure = match phase {
            Phase::Failed(message) => Some(message.clone()),
            Phase::Idle | Phase::Sending(_) => None,
        };
        let label = match phase {
            Phase::Sending(count) => format!("Sending feedback ({count})"),
            Phase::Idle | Phase::Failed(_) => format!("Send feedback ({})", now.sendable),
        };
        let has_failed = failure.is_some();
        let has_button = now.comments > 0;
        (has_button || has_failed).then(|| Self {
            has_button,
            label,
            can_send: has_button && hindrance.is_none() && !matches!(phase, Phase::Sending(_)),
            notice: failure.or_else(|| hindrance.map(|why| why.message().to_owned())),
            has_failed,
        })
    }
}

/// The comments that went with an attachment.
pub fn sent_of(comments: &[Comment], attachment: &ReviewAttachment) -> Vec<Comment> {
    use paseo_content::diff::Side;
    use paseo_protocol::ReviewAttachmentCommentSide as WireSide;
    let went = |comment: &&Comment| {
        attachment.comments.iter().any(|sent| {
            let side = match sent.side {
                WireSide::Old => Side::Old,
                WireSide::New => Side::New,
            };
            sent.file_path == comment.spot.path
                && side == comment.spot.side
                && sent.line_number == comment.spot.number.cast_signed()
                && sent.body == comment.text
        })
    };
    comments.iter().filter(went).cloned().collect()
}
