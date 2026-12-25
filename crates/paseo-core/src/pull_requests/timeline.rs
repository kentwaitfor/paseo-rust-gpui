//! What people wrote about a pull request.

use crate::names::by_language;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    pub number: u64,
    /// The oldest first.
    pub entries: Vec<Entry>,
    /// The host has more than this.
    pub is_cut: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    /// `None` if the account is gone.
    pub author: Option<Author>,
    pub body: String,
    /// In milliseconds since 1970, or 0 if the host does not say.
    pub at: i64,
    pub url: String,
    /// The conversation that it belongs to, also if that is about no line.
    pub thread: Option<Thread>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    pub id: Option<String>,
    /// `None` if that is no question, or if the host says it with the line.
    pub is_resolved: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Author {
    pub login: Option<String>,
    pub url: Option<String>,
    pub picture: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Review(Verdict),
    Comment(Option<Remark>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Approved,
    ChangesRequested,
    Commented,
}

/// Where a comment on the changed lines belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remark {
    /// The review that it is a part of.
    pub review: Option<String>,
    pub thread: Option<String>,
    pub path: String,
    pub first_line: Option<u64>,
    pub line: Option<u64>,
    /// `None` if the host does not say.
    pub is_resolved: Option<bool>,
    /// The lines are different since. `None` if the host does not say.
    pub is_outdated: Option<bool>,
}

impl Timeline {
    pub fn new(number: u64, mut entries: Vec<Entry>, is_cut: bool) -> Self {
        entries.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| by_language(&a.id, &b.id)));
        Self {
            number,
            entries,
            is_cut,
        }
    }
}

/// Why there is nothing to read about a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoTimeline {
    pub reason: NoTimelineReason,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoTimelineReason {
    NotFound,
    Forbidden,
    Unknown,
}
