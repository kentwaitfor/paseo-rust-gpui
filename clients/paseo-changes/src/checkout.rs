//! What Git says about a folder.

use paseo_protocol::{
    CheckoutStatusResponsePayload as Answered, CheckoutStatusUpdatePayloadMain as Pushed,
};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checkout {
    /// None if the folder is in no repository, or if nobody knows because of `error`.
    pub git: Option<Git>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Git {
    /// None for a commit without a branch.
    pub branch: Option<String>,
    /// What the branch goes back to.
    pub base: Option<String>,
    /// What changes are compared with. Only daemons since 0.15.0 tell.
    pub comparison_base: Option<String>,
    pub is_dirty: bool,
    /// How many commits the branch has that its base does not have.
    pub ahead: u64,
}

macro_rules! git {
    ($status:expr, $base:expr) => {
        Some(Git {
            branch: $status.current_branch.clone().filter(|name| name != "HEAD"),
            // Older daemons only tell the name to show.
            base: $status.base_ref_exact.clone().unwrap_or($base),
            comparison_base: $status.comparison_base_ref.clone().flatten(),
            is_dirty: $status.is_dirty,
            ahead: $status
                .ahead_behind
                .as_ref()
                .map_or(0, |counts| counts.ahead.0 as u64),
        })
    };
}

macro_rules! read {
    ($kind:ident, $payload:expr) => {{
        let (error, git) = match $payload {
            $kind::Option(status) => (&status.error, None),
            $kind::Option_(status) => (&status.error, git!(status, status.base_ref.clone())),
            $kind::Option__(status) => (&status.error, git!(status, Some(status.base_ref.clone()))),
        };
        Self {
            git,
            error: error.as_ref().map(|error| error.message.clone()),
        }
    }};
}

impl From<&Answered> for Checkout {
    fn from(payload: &Answered) -> Self {
        read!(Answered, payload)
    }
}

impl From<&Pushed> for Checkout {
    fn from(payload: &Pushed) -> Self {
        read!(Pushed, payload)
    }
}

/// One folder can be written in several ways.
pub(crate) fn normal(folder: &str) -> &str {
    match folder.trim_end_matches('/') {
        "" => folder.get(..1).unwrap_or_default(),
        short => short,
    }
}
