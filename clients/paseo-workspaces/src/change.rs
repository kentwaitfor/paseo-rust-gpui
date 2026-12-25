//! The pull request of a workspace.

use paseo_protocol::{
    CreationSnapshotWorkspaceGithubRuntimePullRequest as Said,
    CreationSnapshotWorkspaceGithubRuntimePullRequestChecksItemStatus as CheckStatus,
    CreationSnapshotWorkspaceGithubRuntimePullRequestChecksStatus as AllChecks,
};

/// A pull request, or what other places call it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRequest {
    pub url: String,
    pub number: u64,
    pub state: ChangeState,
    pub checks: Option<Checks>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeState {
    Open,
    Merged,
    Closed,
}

/// One failure is enough, also while others still run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    Passed,
    Failed,
    Running { done: usize, of: usize },
}

impl ChangeRequest {
    pub(crate) fn read(said: &Said) -> Option<Self> {
        let state = match &*said.state {
            _ if said.is_merged => ChangeState::Merged,
            "merged" => ChangeState::Merged,
            "open" => ChangeState::Open,
            _ => ChangeState::Closed,
        };
        Some(Self {
            url: said.url.clone(),
            number: number_in(&said.url)?,
            state,
            checks: Checks::read(said),
        })
    }
}

/// The original only trusts the address.
fn number_in(url: &str) -> Option<u64> {
    let (_, place) = url.split_once("://")?;
    let path = place.split(['?', '#']).next()?;
    let mut parts = path.split('/').skip(1).peekable();
    while let Some(part) = parts.next() {
        let number = parts
            .peek()
            .filter(|next| !next.is_empty() && next.bytes().all(|digit| digit.is_ascii_digit()));
        if let ("pull" | "pulls" | "merge_requests", Some(number)) = (part, number) {
            return number.parse().ok();
        }
    }
    None
}

impl Checks {
    fn read(said: &Said) -> Option<Self> {
        let checks = said.checks.as_deref().unwrap_or_default();
        if checks.is_empty() {
            return match said.checks_status? {
                AllChecks::None => None,
                AllChecks::Success => Some(Self::Passed),
                AllChecks::Failure => Some(Self::Failed),
                AllChecks::Pending => Some(Self::Running { done: 0, of: 1 }),
            };
        }
        if checks
            .iter()
            .any(|check| check.status == CheckStatus::Failure)
        {
            return Some(Self::Failed);
        }
        let is_done = |status| status != CheckStatus::Pending;
        let done = checks.iter().filter(|check| is_done(check.status)).count();
        let of = checks.len();
        Some(if done == of {
            Self::Passed
        } else {
            Self::Running { done, of }
        })
    }

    /// How much is done, in quarters, and never more than there is.
    pub fn quarters(self) -> usize {
        match self {
            Self::Passed | Self::Failed => 4,
            Self::Running { of: 0, .. } => 0,
            Self::Running { done, of } => done * 4 / of,
        }
    }
}
