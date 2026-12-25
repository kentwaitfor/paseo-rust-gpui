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

impl Git {
    /// The base as people call it.
    pub fn base_name(&self) -> Option<&str> {
        let base = self.comparison_base.as_deref().or(self.base.as_deref())?;
        let places = ["refs/heads/", "refs/remotes/"];
        let short = places.iter().find_map(|place| base.strip_prefix(place));
        let short = short.unwrap_or(base).trim();
        (!base.is_empty()).then(|| short.strip_prefix("origin/").unwrap_or(short))
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_has_a_short_name() {
        let name = |base: &str| {
            let git = Git {
                comparison_base: Some(base.to_owned()),
                ..Git::default()
            };
            git.base_name().map(String::from)
        };
        assert_eq!(name("refs/remotes/origin/main").as_deref(), Some("main"));
        assert_eq!(name("refs/heads/fix/a").as_deref(), Some("fix/a"));
        assert_eq!(name("main").as_deref(), Some("main"));
        assert_eq!(name(""), None);
    }
}
