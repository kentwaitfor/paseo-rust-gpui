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
    /// Paseo made this folder for the workspace.
    pub is_own_worktree: bool,
    /// It has a remote that is called origin.
    pub has_remote: bool,
    pub remote: Option<String>,
}

impl Git {
    /// What a worktree is compared with. A branch that is only here says so, because the one of
    /// origin has the same name.
    pub fn base_label(&self) -> Option<String> {
        let base = self.comparison_base.as_deref().or(self.base.as_deref())?;
        if base.is_empty() {
            return None;
        }
        if let Some(name) = base.strip_prefix("refs/heads/") {
            return Some(match self.has_remote {
                true => format!("{name} (local)"),
                false => name.to_owned(),
            });
        }
        let name = base.strip_prefix("refs/remotes/").unwrap_or(base);
        Some(name.strip_prefix("origin/").unwrap_or(name).to_owned())
    }

    /// The base as people call it.
    pub fn base_name(&self) -> Option<&str> {
        let base = self.comparison_base.as_deref().or(self.base.as_deref())?;
        (!base.is_empty()).then(|| short(base))
    }
}

macro_rules! git {
    ($status:expr, $is_own:literal, $base:expr) => {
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
            is_own_worktree: $is_own,
            has_remote: $status.has_remote,
            remote: $status.remote_url.clone(),
        })
    };
}

macro_rules! read {
    ($kind:ident, $payload:expr) => {{
        let (error, git) = match $payload {
            $kind::Option(status) => (&status.error, None),
            $kind::Option_(status) => (&status.error, git!(status, false, status.base_ref.clone())),
            $kind::Option__(status) => {
                let base = Some(status.base_ref.clone());
                (&status.error, git!(status, true, base))
            }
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

/// The name of a branch without the place where it is.
pub(crate) fn short(reference: &str) -> &str {
    let reference = reference.trim();
    let places = ["refs/heads/", "refs/remotes/"];
    let name = places
        .iter()
        .find_map(|place| reference.strip_prefix(place));
    let name = name.unwrap_or(reference).trim();
    name.strip_prefix("origin/").unwrap_or(name)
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
    fn a_base_that_is_only_here_says_so() {
        let label = |base: &str, has_remote| {
            let git = Git {
                comparison_base: Some(base.to_owned()),
                has_remote,
                ..Git::default()
            };
            git.base_label()
        };
        assert_eq!(
            label("refs/heads/main", true).as_deref(),
            Some("main (local)")
        );
        assert_eq!(label("refs/heads/main", false).as_deref(), Some("main"));
        assert_eq!(
            label("refs/remotes/origin/main", true).as_deref(),
            Some("main")
        );
        assert_eq!(
            label("refs/remotes/fork/main", true).as_deref(),
            Some("fork/main")
        );
        assert_eq!(label("", true), None);
    }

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
