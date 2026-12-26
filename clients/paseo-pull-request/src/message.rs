//! What one person wrote.

use paseo_protocol::{
    PullRequestTimelineResponsePayloadItemsItem as Told,
    PullRequestTimelineResponsePayloadItemsItemCommentLocation as ToldPlace,
    PullRequestTimelineResponsePayloadItemsItemReviewReviewState as ToldVerdict,
};

use crate::text::{age, is_blank};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    pub kind: MessageKind,
    pub author: String,
    /// Where the author's picture is.
    pub avatar: Option<String>,
    /// As markdown.
    pub body: String,
    /// Such as "2h ago".
    pub age: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageKind {
    Comment(Comment),
    Review(Verdict),
}

/// Where a comment belongs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Comment {
    /// The review that it was sent with.
    pub review: Option<String>,
    pub thread: Option<String>,
    /// Of the thread, if it has no place in a file.
    pub is_resolved: Option<bool>,
    pub place: Option<Place>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Approved,
    ChangesRequested,
    Commented,
}

impl Verdict {
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::ChangesRequested => "changes_requested",
            Self::Commented => "commented",
        }
    }
}

/// Lines of a file that somebody writes about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub line: Option<u64>,
    pub start_line: Option<u64>,
    pub thread: Option<String>,
    pub is_resolved: Option<bool>,
    /// The lines have changed since.
    pub is_outdated: Option<bool>,
}

impl From<&ToldPlace> for Place {
    fn from(told: &ToldPlace) -> Self {
        Self {
            path: told.path.clone(),
            line: told.line.as_ref().map(|line| line.0 as u64),
            start_line: told.start_line.as_ref().map(|line| line.0 as u64),
            thread: told.thread_id.clone(),
            is_resolved: told.is_resolved,
            is_outdated: told.is_outdated,
        }
    }
}

impl Place {
    /// Such as "src/foo.ts:12-14".
    pub fn label(&self) -> String {
        let path = &self.path;
        match (self.start_line, self.line) {
            (Some(start), Some(line)) => format!("{path}:{start}-{line}"),
            (None, Some(line)) => format!("{path}:{line}"),
            (_, None) => path.clone(),
        }
    }

    /// With all that is known about the thread there.
    pub(crate) fn details(&self) -> String {
        /// Longer names of threads say nothing to a person.
        const LONGEST: usize = 24;
        let either = |is: Option<bool>, yes, no| is.map(|is| if is { yes } else { no });
        let mut parts = vec![self.label()];
        parts.extend(either(self.is_resolved, "resolved", "unresolved").map(String::from));
        parts.extend(either(self.is_outdated, "outdated", "current").map(String::from));
        let thread = self.thread.as_deref().filter(|id| !id.is_empty());
        let thread = thread.filter(|id| id.encode_utf16().count() <= LONGEST);
        parts.extend(thread.map(|id| format!("thread {id}")));
        parts.join(" · ")
    }
}

impl Message {
    /// `None` if there is nothing to see of it.
    pub(crate) fn read(told: &Told, now: f64) -> Option<Self> {
        macro_rules! message {
            ($told:expr, $kind:expr) => {
                Self {
                    id: $told.id.clone().unwrap_or_default(),
                    kind: $kind,
                    author: $told.author.clone().unwrap_or_else(|| "unknown".into()),
                    avatar: $told
                        .avatar_url
                        .clone()
                        .flatten()
                        .filter(|url| !url.is_empty()),
                    body: $told.body.clone().unwrap_or_default(),
                    age: age($told.created_at.as_ref().map_or(0., |time| time.0), now),
                    url: $told.url.clone().unwrap_or_default(),
                }
            };
        }
        let message = match told {
            Told::Comment(told) => message!(
                told,
                MessageKind::Comment(Comment {
                    review: told.review_id.clone(),
                    thread: told.thread_id.clone(),
                    is_resolved: told.thread_is_resolved,
                    place: told.location.as_ref().map(Place::from),
                })
            ),
            Told::Review(told) => message!(
                told,
                MessageKind::Review(match told.review_state {
                    Some(ToldVerdict::Approved) => Verdict::Approved,
                    Some(ToldVerdict::ChangesRequested) => Verdict::ChangesRequested,
                    Some(ToldVerdict::Commented) | None => Verdict::Commented,
                })
            ),
        };
        let says_nothing = match message.kind {
            MessageKind::Comment(_) | MessageKind::Review(Verdict::Commented) => {
                is_blank(&message.body)
            }
            MessageKind::Review(_) => false,
        };
        (!says_nothing).then_some(message)
    }

    pub const fn verdict(&self) -> Option<Verdict> {
        match self.kind {
            MessageKind::Review(verdict) => Some(verdict),
            MessageKind::Comment(_) => None,
        }
    }

    pub(crate) const fn comment(&self) -> Option<&Comment> {
        match &self.kind {
            MessageKind::Comment(comment) => Some(comment),
            MessageKind::Review(_) => None,
        }
    }

    pub(crate) fn place(&self) -> Option<&Place> {
        self.comment()?.place.as_ref()
    }

    pub fn has_body(&self) -> bool {
        !is_blank(&self.body)
    }

    /// What the author did.
    pub const fn verb(&self) -> &'static str {
        match self.kind {
            MessageKind::Comment(_) => "commented",
            MessageKind::Review(Verdict::Approved) => "approved",
            MessageKind::Review(Verdict::ChangesRequested) => "requested changes",
            MessageKind::Review(Verdict::Commented) => "reviewed",
        }
    }

    /// It has something to say to an agent.
    pub fn is_for_chat(&self) -> bool {
        self.has_body() || self.verdict() == Some(Verdict::ChangesRequested)
    }
}
