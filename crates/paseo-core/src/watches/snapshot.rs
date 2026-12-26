//! What a code host says about a pull request now.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Open,
    Closed,
    Merged,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Merged => "merged",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckState {
    Pending,
    Failed,
    Passed,
    /// Neither, such as one that was skipped.
    Neutral,
}

impl CheckState {
    /// All checks together. Without any, nobody can say that they passed.
    pub fn of_all(checks: &[Check]) -> Self {
        let has = |state| checks.iter().any(|check| check.state == state);
        if checks.is_empty() {
            Self::Neutral
        } else if has(Self::Failed) {
            Self::Failed
        } else if has(Self::Pending) {
            Self::Pending
        } else {
            Self::Passed
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// Another run of the same check has another one.
    pub id: String,
    pub name: String,
    pub state: CheckState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Where the pull request stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: State,
    /// The newest commit.
    pub head_sha: String,
    pub checks_state: CheckState,
    pub checks: Vec<Check>,
    /// The code host's word for it.
    pub review_decision: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    Comment,
    /// A comment on a line of the changes.
    InlineComment,
    Review,
    Approval,
    MergeQueueRemoval,
}

impl ActivityKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Comment => "comment",
            Self::InlineComment => "inline comment",
            Self::Review => "review",
            Self::Approval => "approval",
            Self::MergeQueueRemoval => "merge queue removal",
        }
    }
}

/// Something that somebody did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub id: String,
    pub kind: ActivityKind,
    pub url: String,
    /// When it was last changed. `None` if that cannot happen.
    pub updated_at: Option<String>,
    /// What agents get to read about it, instead of the usual words.
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub status: Status,
    pub activity: Vec<Activity>,
}
