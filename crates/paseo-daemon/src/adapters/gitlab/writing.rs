//! Reads what people wrote about a merge request.

use paseo_core::pull_requests::{
    Author, Entry, Kind, NoTimeline, NoTimelineReason, Remark, Thread, Timeline,
};
use serde::Deserialize;
use serde::de::IgnoredAny;

use super::{Failure, GitLab, Place, is_about_the_sign_in};
use crate::adapters::host_program::{moment, not_null};

/// How many conversations GitLab returns at once. The others are not read.
const PAGE: usize = 100;

impl GitLab {
    pub(super) async fn timeline(
        &self,
        place: &Place,
        number: u64,
    ) -> Result<Timeline, NoTimeline> {
        let found = self.merge_request(place, number).await;
        let found = found.map_err(|failure| why_not(&failure))?;
        let project = found.project().ok_or_else(|| NoTimeline {
            reason: NoTimelineReason::NotFound,
            message: "GitLab merge request project path is unavailable".into(),
        })?;
        let path = format!(
            "projects/{}/merge_requests/{}/discussions",
            project.encoded(),
            found.iid
        );
        let first = format!("{path}?per_page={PAGE}");
        let discussions: Vec<Discussion> = self
            .ask(place, &["api", &first])
            .await
            .map_err(|failure| why_not(&failure))?;
        let is_cut = discussions.len() >= PAGE && {
            // `glab` does not say how many there are, so this asks whether there is one more.
            let next = format!("{path}?per_page=1&page={}", PAGE + 1);
            let more = self.ask::<Vec<IgnoredAny>>(place, &["api", &next]).await;
            more.is_ok_and(|more| more.is_empty()) == false
        };
        let entries = discussions
            .into_iter()
            .flat_map(|discussion| discussion.entries(&found.web_url));
        Ok(Timeline::new(number, entries.collect(), is_cut))
    }
}

fn why_not(failure: &Failure) -> NoTimeline {
    let reason = match failure {
        Failure::SignedOut { .. } => NoTimelineReason::Forbidden,
        Failure::Refused { said, .. } => {
            let words = said.to_lowercase();
            let says = |parts: [&str; 2]| parts.iter().any(|part| words.contains(part));
            match () {
                () if says(["404", "not found"]) => NoTimelineReason::NotFound,
                () if says(["403", "forbidden"]) || is_about_the_sign_in(said) => {
                    NoTimelineReason::Forbidden
                }
                () => NoTimelineReason::Unknown,
            }
        }
        _ => NoTimelineReason::Unknown,
    };
    NoTimeline {
        reason,
        message: failure.explanation(),
    }
}

#[derive(Deserialize)]
struct Discussion {
    id: String,
    /// It has no answers, and can have none.
    #[serde(default, deserialize_with = "not_null")]
    individual_note: Option<bool>,
    #[serde(default)]
    notes: Vec<Note>,
}

#[derive(Deserialize)]
struct Note {
    id: u64,
    body: Option<String>,
    /// GitLab wrote it, for example about an approval.
    #[serde(default, deserialize_with = "not_null")]
    system: Option<bool>,
    created_at: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    resolvable: Option<bool>,
    #[serde(default, deserialize_with = "not_null")]
    resolved: Option<bool>,
    author: Option<Account>,
    position: Option<Position>,
}

#[derive(Deserialize)]
struct Account {
    #[serde(default, deserialize_with = "not_null")]
    username: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    name: Option<String>,
    web_url: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct Position {
    new_path: Option<String>,
    old_path: Option<String>,
    #[serde(flatten)]
    line: Line,
    line_range: Option<Range>,
}

#[derive(Deserialize)]
struct Range {
    start: Option<Line>,
}

#[derive(Deserialize)]
struct Line {
    new_line: Option<u64>,
    old_line: Option<u64>,
}

impl Line {
    fn number(&self) -> Option<u64> {
        self.new_line.or(self.old_line)
    }
}

impl Discussion {
    fn entries(self, page: &str) -> Vec<Entry> {
        // Older GitLabs do not say whether it is one.
        let is_thread = self
            .individual_note
            .map_or(self.notes.len() > 1, |is_alone| !is_alone);
        let notes = self.notes.into_iter();
        let notes = notes.filter(|note| note.system != Some(true));
        let entries = notes.map(|note| note.entry(&self.id, is_thread, page));
        entries.collect()
    }
}

impl Note {
    fn entry(self, discussion: &str, is_thread: bool, page: &str) -> Entry {
        // Most comments ask nothing, so they are not open either.
        let is_resolved = (self.resolvable == Some(true)).then(|| self.resolved.unwrap_or(false));
        let place = self.position.and_then(|position| {
            let line = position.line.number();
            let start = position.line_range.and_then(|range| range.start);
            let first = start.and_then(|start| start.number());
            let path = position.new_path.or(position.old_path);
            Some(Remark {
                review: None,
                thread: Some(discussion.to_owned()),
                path: path.filter(|path| !path.is_empty())?,
                first_line: first.filter(|_| first != line),
                line,
                is_resolved,
                is_outdated: None,
            })
        });
        let thread = Thread {
            id: is_thread.then(|| discussion.to_owned()),
            is_resolved: is_resolved.filter(|_| place.is_none()),
        };
        Entry {
            id: self.id.to_string(),
            kind: Kind::Comment(place),
            author: self.author.map(|author| Author {
                login: author.username.or(author.name),
                url: author.web_url,
                picture: author.avatar_url,
            }),
            body: self.body.unwrap_or_default(),
            at: moment(self.created_at.as_deref()),
            url: format!("{page}#note_{}", self.id),
            thread: Some(thread),
        }
    }
}
