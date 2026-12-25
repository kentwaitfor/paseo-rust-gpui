//! Reads what people wrote about a pull request.

use paseo_core::pull_requests::{
    Author, Entry, Kind, NoTimeline, NoTimelineReason, Remark, Timeline, Verdict,
};
use paseo_core::remotes::Repository;
use serde::Deserialize;

use super::pictures::with_pictures;
use super::{Failure, GitHub, Place};
use crate::adapters::host_program::{lenient, moment};

const QUESTION: &str = "
query PullRequestTimeline($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      number
      reviews(first: 100) {
        nodes {
          id
          state
          body
          bodyHTML
          url
          submittedAt
          author {
            login
            url
            avatarUrl
          }
        }
        pageInfo {
          hasNextPage
        }
      }
      comments(first: 100) {
        nodes {
          id
          body
          bodyHTML
          url
          createdAt
          author {
            login
            url
            avatarUrl
          }
        }
        pageInfo {
          hasNextPage
        }
      }
      reviewThreads(first: 100) {
        nodes {
          id
          path
          line
          startLine
          isResolved
          isOutdated
          comments(first: 100) {
            nodes {
              id
              body
              bodyHTML
              url
              createdAt
              author {
                login
                url
                avatarUrl
              }
              pullRequestReview {
                id
              }
            }
            pageInfo {
              hasNextPage
            }
          }
        }
        pageInfo {
          hasNextPage
        }
      }
    }
  }
}";

impl GitHub {
    pub async fn timeline(
        &self,
        place: &Place,
        repository: &Repository,
        number: u64,
    ) -> Result<Timeline, NoTimeline> {
        let query = format!("query={QUESTION}");
        let owner = format!("owner={}", repository.owner);
        let name = format!("name={}", repository.name);
        let asked = format!("number={number}");
        let args = [
            "api", "graphql", "-f", &query, "-F", &owner, "-F", &name, "-F", &asked,
        ];
        let answer = self.run(place, &args).await;
        let answer = answer.and_then(|printed| self.program.read::<Answer>(&printed, "{}"));
        let answer = answer.map_err(|failure| why_not(&failure))?;
        let found = answer.data.and_then(|data| data.repository);
        let found = found.and_then(|repository| repository.pull_request);
        let found = found.ok_or_else(|| NoTimeline {
            reason: NoTimelineReason::NotFound,
            message: "Pull request not found".into(),
        })?;
        Ok(found.timeline(number))
    }
}

fn why_not(failure: &Failure) -> NoTimeline {
    let message = failure.explanation();
    let words = message.to_lowercase();
    let says = |parts: &[&str]| parts.iter().any(|part| words.contains(part));
    let reason = match failure {
        Failure::SignedOut { .. } => NoTimelineReason::Forbidden,
        Failure::Refused { said, .. } if !said.is_empty() => {
            let gone = [
                "could not resolve to a pullrequest",
                "pull request not found",
                "pullrequest not found",
            ];
            let forbidden = [
                "forbidden",
                "resource not accessible",
                "permission",
                "access denied",
                "requires authentication",
                "http 403",
            ];
            match () {
                () if says(&gone) => NoTimelineReason::NotFound,
                () if says(&forbidden) => NoTimelineReason::Forbidden,
                () => NoTimelineReason::Unknown,
            }
        }
        _ => NoTimelineReason::Unknown,
    };
    NoTimeline { reason, message }
}

#[derive(Deserialize)]
struct Answer {
    data: Option<Data>,
}

#[derive(Deserialize)]
struct Data {
    repository: Option<Found>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    pull_request: Option<PullRequest>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequest {
    number: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    reviews: Page<Review>,
    #[serde(default, deserialize_with = "lenient")]
    comments: Page<Comment>,
    #[serde(default, deserialize_with = "lenient")]
    review_threads: Page<Thread>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", bound = "T: serde::de::DeserializeOwned")]
struct Page<T> {
    #[serde(default, deserialize_with = "lenient")]
    nodes: Vec<T>,
    #[serde(default, deserialize_with = "lenient")]
    page_info: PageInfo,
}

impl<T> Default for Page<T> {
    fn default() -> Self {
        Self {
            nodes: vec![],
            page_info: PageInfo::default(),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    #[serde(default, deserialize_with = "lenient")]
    has_next_page: bool,
}

#[derive(Deserialize)]
struct Review {
    #[serde(default, deserialize_with = "lenient")]
    state: String,
    #[serde(flatten)]
    comment: Comment,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Comment {
    #[serde(default, deserialize_with = "lenient")]
    id: String,
    #[serde(default, deserialize_with = "lenient")]
    body: Option<String>,
    #[serde(default, rename = "bodyHTML", deserialize_with = "lenient")]
    page: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    url: String,
    /// A review says instead when it was handed in.
    #[serde(default, alias = "submittedAt", deserialize_with = "lenient")]
    created_at: Option<String>,
    author: Option<Account>,
    #[serde(default, deserialize_with = "lenient")]
    pull_request_review: Option<Named>,
}

#[derive(Deserialize)]
struct Named {
    #[serde(default, deserialize_with = "lenient")]
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    login: Option<String>,
    url: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Thread {
    #[serde(default, deserialize_with = "lenient")]
    id: String,
    #[serde(default, deserialize_with = "lenient")]
    path: String,
    #[serde(default, deserialize_with = "lenient")]
    line: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    start_line: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    is_resolved: bool,
    #[serde(default, deserialize_with = "lenient")]
    is_outdated: bool,
    #[serde(default, deserialize_with = "lenient")]
    comments: Page<Comment>,
}

impl PullRequest {
    fn timeline(self, asked: u64) -> Timeline {
        let threads = self.review_threads;
        let has_more = |thread: &Thread| thread.comments.page_info.has_next_page;
        let is_cut = self.reviews.page_info.has_next_page
            || self.comments.page_info.has_next_page
            || threads.page_info.has_next_page
            || threads.nodes.iter().any(has_more);
        let on_lines: Vec<Entry> = threads
            .nodes
            .into_iter()
            .flat_map(Thread::entries)
            .collect();
        let is_on_lines = |comment: &Comment| {
            let mut ids = on_lines.iter().map(|entry| &entry.id);
            !comment.id.is_empty() && ids.any(|id| *id == comment.id)
        };
        let comments = self.comments.nodes.into_iter();
        let comments = comments.filter(|comment| !is_on_lines(comment));
        let comments: Vec<Entry> = comments
            .map(|comment| comment.entry(Kind::Comment(None)))
            .collect();
        let reviews = self.reviews.nodes.into_iter().filter_map(Review::entry);
        let entries = reviews.chain(comments).chain(on_lines).collect();
        Timeline::new(self.number.unwrap_or(asked), entries, is_cut)
    }
}

impl Review {
    /// `None` if it neither says nor decides anything.
    fn entry(self) -> Option<Entry> {
        let body = self.comment.body.as_deref().unwrap_or_default();
        let verdict = match self.state.as_str() {
            "APPROVED" => Verdict::Approved,
            "CHANGES_REQUESTED" => Verdict::ChangesRequested,
            "COMMENTED" => Verdict::Commented,
            _ if body.trim().is_empty() => return None,
            _ => Verdict::Commented,
        };
        Some(self.comment.entry(Kind::Review(verdict)))
    }
}

impl Thread {
    fn entries(self) -> Vec<Entry> {
        let remark = |review: Option<Named>| Remark {
            review: review.map(|review| review.id).filter(|id| !id.is_empty()),
            thread: Some(self.id.clone()).filter(|id| !id.is_empty()),
            path: self.path.clone(),
            first_line: self.start_line,
            line: self.line,
            is_resolved: Some(self.is_resolved),
            is_outdated: Some(self.is_outdated),
        };
        let comments = self.comments.nodes.into_iter();
        let comments = comments.map(|mut comment| {
            let remark = remark(comment.pull_request_review.take());
            comment.entry(Kind::Comment(Some(remark)))
        });
        comments.collect()
    }
}

impl Comment {
    fn entry(self, kind: Kind) -> Entry {
        let page = self.page.unwrap_or_default();
        Entry {
            id: self.id,
            kind,
            author: self.author.map(|author| Author {
                login: author.login,
                url: author.url,
                picture: author.avatar_url,
            }),
            body: with_pictures(self.body.unwrap_or_default(), &page),
            at: moment(self.created_at.as_deref()),
            url: self.url,
            thread: None,
        }
    }
}
