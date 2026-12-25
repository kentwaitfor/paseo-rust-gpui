//! Reads what people wrote about a pull request.

use futures_util::{StreamExt, join, stream};
use paseo_core::pull_requests::{
    Author, Entry, Kind, NoTimeline, NoTimelineReason, Remark, Timeline, Verdict,
};
use paseo_core::remotes::Repository;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

use super::{Failure, Gitea, Manner, Place, is_about_the_sign_in, path_of};
use crate::adapters::host_program::{moment, not_null};

const PAGE: usize = 50;
const MOST_PAGES: usize = 4;
/// Every review starts a program for its comments.
const AT_ONCE: usize = 5;

/// Some things that people wrote, and whether there are more.
type Some<T> = (Vec<T>, bool);

impl Gitea {
    pub(super) async fn timeline(
        &self,
        place: &Place,
        repository: &Repository,
        number: u64,
    ) -> Result<Timeline, NoTimeline> {
        let viewed = self.view(place, number).await;
        let viewed = viewed.map_err(|failure| why_not(&failure))?;
        let path = path_of(Some(repository));
        let comments = format!("{path}/issues/{number}/comments");
        let reviews = format!("{path}/pulls/{number}/reviews");
        let (comments, found) = join!(
            self.written::<Comment>(place, &comments),
            self.written::<Review>(place, &reviews)
        );
        // One of the two is still of use.
        let (comments, found) = match (comments, found) {
            (Err(failure), Err(_)) => return Err(why_not(&failure)),
            (comments, found) => (comments.unwrap_or_default(), found.unwrap_or_default()),
        };
        let with_remarks = found.0.iter().filter(|review| review.comments_count > 0);
        let paths = with_remarks.map(|review| format!("{reviews}/{}/comments", review.id));
        let paths: Vec<String> = paths.collect();
        let remarks = paths
            .into_iter()
            .map(|path| async move { self.written::<Written>(place, &path).await });
        let remarks: Vec<_> = stream::iter(remarks).buffered(AT_ONCE).collect().await;
        let remarks: Vec<Some<Written>> = remarks.into_iter().filter_map(Result::ok).collect();

        let is_cut = comments.1 || found.1 || remarks.iter().any(|(_, is_cut)| *is_cut);
        let by_people = comments.0.into_iter().filter(Comment::is_by_people);
        let mut entries: Vec<Entry> = by_people.map(|it| it.entry(&viewed.url)).collect();
        entries.extend(found.0.into_iter().map(Review::entry));
        let remarks = remarks.into_iter().flat_map(|(remarks, _)| remarks);
        entries.extend(remarks.map(Written::entry));
        Ok(Timeline::new(number, entries, is_cut))
    }

    async fn written<T: DeserializeOwned>(
        &self,
        place: &Place,
        path: &str,
    ) -> Result<Some<T>, Failure> {
        let mut all = vec![];
        for page in 1..=MOST_PAGES {
            let path = format!("{path}?page={page}&limit={PAGE}");
            let some = self.list(place, Manner::Plain, &path).await?;
            let is_last = some.len() < PAGE;
            all.extend(some);
            if is_last {
                return Ok((all, false));
            }
        }
        Ok((all, true))
    }
}

fn why_not(failure: &Failure) -> NoTimeline {
    let (reason, message) = match failure {
        Failure::SignedOut { .. } | Failure::NotInstalled(_) => {
            (NoTimelineReason::Forbidden, failure.to_string())
        }
        Failure::Refused { said, .. } => {
            let words = said.to_lowercase();
            let says = |parts: [&str; 2]| parts.iter().any(|part| words.contains(part));
            let reason = match () {
                () if says(["404", "not found"]) => NoTimelineReason::NotFound,
                () if says(["403", "forbidden"]) || is_about_the_sign_in(said) => {
                    NoTimelineReason::Forbidden
                }
                () => NoTimelineReason::Unknown,
            };
            (reason, failure.explanation())
        }
        _ => (NoTimelineReason::Unknown, failure.to_string()),
    };
    NoTimeline { reason, message }
}

#[derive(Deserialize)]
struct Account {
    #[serde(default, deserialize_with = "not_null")]
    login: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    full_name: Option<String>,
    html_url: Option<String>,
    avatar_url: Option<String>,
}

fn author(account: Option<Account>) -> Option<Author> {
    account.map(|account| Author {
        login: account.login.or(account.full_name),
        url: account.html_url,
        picture: account.avatar_url,
    })
}

/// About the whole pull request.
#[derive(Deserialize)]
struct Comment {
    id: u64,
    #[serde(default, deserialize_with = "not_null")]
    html_url: Option<String>,
    user: Option<Account>,
    #[serde(default)]
    body: String,
    #[serde(default, deserialize_with = "not_null")]
    created_at: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    r#type: Option<String>,
}

impl Comment {
    /// Gitea wrote the others, for example about a new title.
    fn is_by_people(&self) -> bool {
        self.r#type.as_deref().is_none_or(|kind| kind == "comment")
    }

    fn entry(self, page: &str) -> Entry {
        let url = self.html_url;
        Entry {
            id: self.id.to_string(),
            kind: Kind::Comment(None),
            author: author(self.user),
            body: self.body,
            at: moment(self.created_at.as_deref()),
            url: url.unwrap_or_else(|| format!("{page}#issuecomment-{}", self.id)),
            thread: None,
        }
    }
}

#[derive(Deserialize)]
struct Review {
    id: u64,
    user: Option<Account>,
    state: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    comments_count: u64,
    #[serde(default, deserialize_with = "not_null")]
    submitted_at: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    updated_at: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    html_url: Option<String>,
}

impl Review {
    fn entry(self) -> Entry {
        let at = self.submitted_at.or(self.updated_at);
        Entry {
            id: self.id.to_string(),
            kind: Kind::Review(match &*self.state.trim().to_uppercase() {
                "APPROVED" | "APPROVE" => Verdict::Approved,
                "REQUEST_CHANGES" | "REQUESTED_CHANGES" | "CHANGES_REQUESTED" => {
                    Verdict::ChangesRequested
                }
                _ => Verdict::Commented,
            }),
            author: author(self.user),
            body: self.body,
            at: moment(at.as_deref()),
            url: self.html_url.unwrap_or_default(),
            thread: None,
        }
    }
}

/// A comment of a review.
#[derive(Deserialize)]
struct Written {
    id: u64,
    #[serde(default)]
    body: String,
    user: Option<Account>,
    #[serde(default, deserialize_with = "not_null")]
    pull_request_review_id: Option<u64>,
    #[serde(default, deserialize_with = "not_null")]
    created_at: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    updated_at: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    path: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    position: Option<u64>,
    #[serde(default, deserialize_with = "not_null")]
    original_position: Option<u64>,
    /// Who said that this is done. `None` if an older host does not know, and `Some(None)` if nobody did.
    #[serde(default, deserialize_with = "present")]
    resolver: Option<Option<Account>>,
    #[serde(default, deserialize_with = "not_null")]
    html_url: Option<String>,
}

fn present<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Option<Account>>, D::Error> {
    Option::deserialize(from).map(Some)
}

impl Written {
    fn entry(self) -> Entry {
        // Gitea has no name for a conversation, but its comments are all at the same place.
        let anchor = match self.position.or(self.original_position) {
            Some(position) => format!("pos-{position}"),
            None => format!("comment-{}", self.id),
        };
        let review = self.pull_request_review_id.map(|id| id.to_string());
        let path = self.path.filter(|path| !path.is_empty());
        let at = self.created_at.or(self.updated_at);
        Entry {
            id: self.id.to_string(),
            kind: Kind::Comment(path.map(|path| Remark {
                review,
                thread: Some(format!("{path}#{anchor}")),
                path,
                first_line: None,
                line: self.position,
                is_resolved: self.resolver.map(|resolver| resolver.is_some()),
                is_outdated: None,
            })),
            author: author(self.user),
            body: self.body,
            at: moment(at.as_deref()),
            url: self.html_url.unwrap_or_default(),
            thread: None,
        }
    }
}
