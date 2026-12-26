//! Looks at the pull requests that agents watch. GitHub says what is new page by page, and one question asks for pages of
//! many pull requests.

use std::collections::{HashSet, VecDeque};
use std::fmt::Write;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use jiff::Timestamp;
use paseo_core::remotes::{HostKind, Repository, is_github};
use paseo_core::watches::{
    Activity, ActivityKind, Check, CheckState, Snapshot, State, Status as Standing,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::batch::{TOGETHER, locked, repository};
use super::{GitHub, Place, user};
use crate::adapters::host_program::{moment, web_address};
use crate::code_hosts::{AskedRequest, Failure, Pace, Pause, Watching};

const NO_URL: &str = "Enter a GitHub pull request URL.";
/// With these, `gh` would send the user's token for one host to another one.
const TOKENS: [&str; 4] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
];

const CHECK: &str = "
  __typename
  ... on CheckRun {
    id databaseId name status conclusion detailsUrl startedAt completedAt
    checkSuite { workflowRun { databaseId workflow { name } } }
  }
  ... on StatusContext { id context state targetUrl createdAt }
";
const REVIEW: &str = "id url submittedAt lastEditedAt";
const INLINE: &str = "id url publishedAt lastEditedAt";
/// GitHub counts what a question could return, also if there is less, so these pages are small.
const THREADS: usize = 20;
const PAGE: usize = 100;
/// The checks of a merge queue run on a branch of their own, so only this shows that they failed.
const REMOVALS: &str = "timelineItems(last: 10, itemTypes: [REMOVED_FROM_MERGE_QUEUE_EVENT]) {
    nodes { ... on RemovedFromMergeQueueEvent { id reason } }
  }";

/// The parts of the address of a pull request.
struct Named<'a> {
    host: &'a str,
    owner: &'a str,
    name: &'a str,
    number: u32,
}

impl<'a> Named<'a> {
    fn read(address: &'a str) -> Option<Self> {
        let start = address.get(..8)?;
        let rest = &address[8..];
        let end = rest.find(['?', '#']).unwrap_or(rest.len());
        let (path, more) = rest.split_at(end);
        let path = path.strip_suffix('/').unwrap_or(path);
        let parts: Vec<_> = path.split('/').collect();
        let [host, owner, name, word, number] = parts[..] else {
            return None;
        };
        let has_only = |text: &str, others: &[u8]| {
            let mut bytes = text.bytes();
            let fits = |byte: u8| byte.is_ascii_alphanumeric() || others.contains(&byte);
            !text.is_empty() && bytes.all(fits)
        };
        let fits = start.eq_ignore_ascii_case("https://")
            && word.eq_ignore_ascii_case("pull")
            && has_only(host, b".-")
            && has_only(owner, b"_-")
            && has_only(name, b"_.-")
            && !matches!(name, "." | "..")
            && has_only(number, b"")
            && !more.contains(char::is_whitespace);
        let number = number.parse::<i32>().ok().filter(|number| *number > 0);
        Some(Self {
            host: host.strip_suffix('.').unwrap_or(host),
            owner,
            name,
            number: number.filter(|_| fits)?.unsigned_abs(),
        })
    }

    fn repository(&self) -> Repository {
        Repository {
            owner: self.owner.to_owned(),
            name: self.name.to_owned(),
        }
    }
}

impl Watching for GitHub {
    fn url(&self, address: &str) -> Result<String, String> {
        let named = Named::read(address.trim()).ok_or(NO_URL)?;
        let (host, repository) = (named.host, named.repository());
        let place = format!("{host}/{repository}").to_lowercase();
        Ok(format!("https://{place}/pull/{}", named.number))
    }

    fn describe(&self, url: &str) -> String {
        let Some(named) = Named::read(url) else {
            return url.to_owned();
        };
        let (repository, number) = (named.repository(), named.number);
        match named.host {
            "github.com" => format!("{repository} #{number}"),
            host => format!("{host}/{repository} #{number}"),
        }
    }

    fn host(&self, url: &str) -> String {
        Named::read(url).map_or(String::new(), |named| named.host.to_owned())
    }

    fn pace(&self, _: &str) -> Pace {
        Pace::Together
    }

    fn pause(&self, host: &str) -> Option<Pause> {
        let until = self.paused_until(host)?;
        let why = why(until);
        Some(Pause { until, why })
    }

    fn look<'a>(
        &'a self,
        host: &'a str,
        asked: &'a [AskedRequest],
    ) -> BoxFuture<'a, Vec<Result<Snapshot, Failure>>> {
        let looked = self.look_at(host, asked);
        looked
            .map(|all| {
                all.into_iter()
                    .map(|one| one.map_err(Failure::Useless))
                    .collect()
            })
            .boxed()
    }
}

/// One page of what there is to know about a pull request. All but the first one come after a cursor.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Page {
    First,
    Checks(String),
    Comments(String),
    Reviews(String),
    Threads(String),
    /// More comments of the thread with this id.
    Thread(String, String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Nodes<T> {
    nodes: Vec<T>,
    page_info: PageInfo,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    state: String,
    head_ref_oid: String,
    review_decision: Option<String>,
    status_check_rollup: Option<Rollup>,
    comments: Nodes<Value>,
    reviews: Nodes<Value>,
    review_threads: Nodes<Value>,
    timeline_items: Removals,
}

#[derive(Deserialize)]
struct Removals {
    nodes: Vec<Removal>,
}

#[derive(Deserialize)]
struct Removal {
    id: String,
    reason: Option<String>,
}

#[derive(Deserialize)]
struct Rollup {
    state: String,
    contexts: Nodes<Run>,
}

/// The checks of a commit, for the pages after the first one.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Head {
    head_ref_oid: String,
    status_check_rollup: Option<Rollup>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum Run {
    #[serde(rename_all = "camelCase")]
    CheckRun {
        id: String,
        name: String,
        status: String,
        conclusion: Option<String>,
        details_url: Option<String>,
        started_at: Option<String>,
        completed_at: Option<String>,
        check_suite: Option<Suite>,
    },
    #[serde(rename_all = "camelCase")]
    StatusContext {
        id: String,
        context: String,
        target_url: Option<String>,
        state: String,
        created_at: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Suite {
    workflow_run: Option<Workflow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Workflow {
    database_id: Option<i64>,
}

impl Run {
    /// The check, and what tells the newer one of two runs with the same name.
    fn check(self) -> (i64, Check) {
        let state = |word: Option<&str>| match word {
            Some("SUCCESS") => CheckState::Passed,
            Some("EXPECTED" | "PENDING") => CheckState::Pending,
            // A job that takes too long counts as cancelled.
            Some(
                "FAILURE" | "ERROR" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
                | "CANCELLED",
            ) => CheckState::Failed,
            _ => CheckState::Neutral,
        };
        match self {
            Self::CheckRun {
                id,
                name,
                status,
                conclusion,
                details_url,
                started_at,
                completed_at,
                check_suite,
            } => {
                let run = check_suite.and_then(|suite| suite.workflow_run?.database_id);
                let at = || moment(completed_at.or(started_at).as_deref());
                let word = match &*status {
                    "COMPLETED" => conclusion.as_deref(),
                    _ => Some("PENDING"),
                };
                let state = state(word);
                let url = web_address(details_url);
                (
                    run.unwrap_or_else(at),
                    Check {
                        id,
                        name,
                        url,
                        state,
                    },
                )
            }
            Self::StatusContext {
                id,
                context: name,
                target_url,
                state: word,
                created_at,
            } => {
                let (url, state) = (web_address(target_url), state(Some(&word)));
                (
                    moment(created_at.as_deref()),
                    Check {
                        id,
                        name,
                        url,
                        state,
                    },
                )
            }
        }
    }
}

/// Something that somebody wrote.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Written {
    id: String,
    url: String,
    last_edited_at: Option<String>,
    /// Only a comment on the whole pull request has these two.
    created_at: Option<String>,
    updated_at: Option<String>,
    /// Only a review has this, and `null` before it was sent.
    submitted_at: Option<String>,
    /// The same for a comment on a line.
    published_at: Option<String>,
}

#[derive(Deserialize)]
struct Discussion {
    #[serde(default)]
    id: String,
    comments: Nodes<Value>,
}

/// The answer was not in the form that GitHub describes.
#[derive(Debug)]
struct Strange;

fn read<T: DeserializeOwned>(value: &Value) -> Result<T, Strange> {
    T::deserialize(value).map_err(|error| {
        tracing::debug!(%error, "GitHub's answer about a pull request cannot be read");
        Strange
    })
}

/// What is known about one pull request so far.
struct Reading<'a> {
    named: Named<'a>,
    known: &'a Map<String, Value>,
    standing: Option<Standing>,
    /// GitHub's word for all checks.
    rollup: String,
    /// The newest run of each check, by its name.
    runs: IndexMap<String, (i64, Check)>,
    activity: Vec<Activity>,
    /// Comments that are older than this are known.
    known_since: Option<String>,
    /// The pages that were asked for, because GitHub must not lead in a circle.
    asked: HashSet<Page>,
}

impl Reading<'_> {
    fn question(&self, page: &Page) -> String {
        let fields = match page {
            Page::First => format!(
                "
        state headRefOid reviewDecision
        statusCheckRollup {{ state {} }}
        {}
        {}
        {}
        {REMOVALS}
      ",
                connection("contexts", CHECK, None, PAGE),
                conversation(None),
                connection("reviews", REVIEW, None, PAGE),
                threads(None),
            ),
            Page::Checks(after) => {
                let contexts = connection("contexts", CHECK, Some(after), PAGE);
                format!("headRefOid statusCheckRollup {{ state {contexts} }}")
            }
            Page::Comments(before) => conversation(Some(before)),
            Page::Reviews(after) => connection("reviews", REVIEW, Some(after), PAGE),
            Page::Threads(after) => threads(Some(after)),
            Page::Thread(id, after) => {
                let comments = connection("comments", INLINE, Some(after), PAGE);
                let id = json!(id);
                return format!(
                    "node(id: {id}) {{ ... on PullRequestReviewThread {{ {comments} }} }}"
                );
            }
        };
        let repository = repository(&self.named.repository());
        let number = self.named.number;
        format!("{repository} {{\n    pullRequest(number: {number}) {{ {fields} }}\n  }}")
    }

    /// Takes over a page, and returns the ones to ask for next.
    fn accept(&mut self, page: &Page, answer: &Value) -> Result<Vec<Page>, Strange> {
        let request = &answer["pullRequest"];
        let mut next = vec![];
        match page {
            Page::First => self.accept_first(read(request)?, &mut next)?,
            Page::Checks(_) => {
                let head: Head = read(request)?;
                let before = self.standing.as_ref().ok_or(Strange)?;
                let is_same = head.head_ref_oid == before.head_sha;
                let rollup = head.status_check_rollup.filter(|_| is_same);
                let rollup = rollup.filter(|rollup| rollup.state == self.rollup);
                // The checks changed in the meantime, so the pages do not fit together.
                self.add_checks(rollup.ok_or(Strange)?.contexts, &mut next)?;
            }
            Page::Comments(_) => self.add_comments(read(&request["comments"])?, &mut next)?,
            Page::Reviews(_) => self.add_reviews(read(&request["reviews"])?, &mut next)?,
            Page::Threads(_) => self.add_threads(read(&request["reviewThreads"])?, &mut next)?,
            Page::Thread(id, _) => {
                let thread: Discussion = read(answer)?;
                self.add_inline(id, thread.comments, &mut next)?;
            }
        }
        Ok(next)
    }

    fn accept_first(&mut self, request: Request, next: &mut Vec<Page>) -> Result<(), Strange> {
        self.standing = Some(Standing {
            state: match &*request.state {
                "OPEN" => State::Open,
                "CLOSED" => State::Closed,
                "MERGED" => State::Merged,
                _ => return Err(Strange),
            },
            head_sha: request.head_ref_oid,
            checks_state: CheckState::Neutral,
            checks: vec![],
            review_decision: request.review_decision,
        });
        let url = format!(
            "https://{}/{}/pull/{}",
            self.named.host,
            self.named.repository(),
            self.named.number
        );
        // The queue also lets go of a pull request when it merges it.
        let removals = request.timeline_items.nodes.into_iter();
        let removals = removals.filter(|removal| removal.reason.as_deref() != Some("merged"));
        self.activity.extend(removals.map(|removal| {
            let reason = removal.reason.filter(|reason| !reason.is_empty());
            let reason = reason.map_or(String::new(), |reason| format!(" ({reason})"));
            Activity {
                id: removal.id,
                kind: ActivityKind::MergeQueueRemoval,
                url: url.clone(),
                updated_at: None,
                message: Some(format!("Removed from the merge queue{reason}.")),
            }
        }));
        if let Some(rollup) = request.status_check_rollup {
            self.rollup = rollup.state;
            self.add_checks(rollup.contexts, next)?;
        }
        self.add_comments(request.comments, next)?;
        self.add_reviews(request.reviews, next)?;
        self.add_threads(request.review_threads, next)
    }

    /// GitHub's own word for all checks also counts runs that a newer one replaced, so it is of no use.
    fn add_checks(&mut self, page: Nodes<Run>, next: &mut Vec<Page>) -> Result<(), Strange> {
        for run in page.nodes {
            let (at, check) = run.check();
            let known = self.runs.get(&check.name);
            if known.is_none_or(|(before, _)| at > *before) {
                self.runs.insert(check.name.clone(), (at, check));
            }
        }
        follow(&page.page_info, Page::Checks, next)
    }

    fn add_comments(&mut self, page: Nodes<Value>, next: &mut Vec<Page>) -> Result<(), Strange> {
        let comments: Vec<Written> = read(&Value::from(page.nodes))?;
        let mut is_enough = false;
        // From the newest to the oldest. The rest is known after a comment that agents know in the state that it has now,
        // but only below its time: others can have the same one.
        for comment in comments.iter().rev() {
            let updated_at = comment.updated_at.as_deref().ok_or(Strange)?;
            let known = self.known.get(&comment.id).and_then(Value::as_str);
            if self.known_since.is_none() && known == Some(updated_at) {
                self.known_since = Some(updated_at.to_owned());
            }
            let since = self.known_since.as_deref();
            is_enough = is_enough || since.is_some_and(|since| updated_at < since);
        }
        for comment in comments {
            let at = comment.created_at.clone().ok_or(Strange)?;
            self.add(comment, Some(at), ActivityKind::Comment);
        }
        match is_enough {
            true => Ok(()),
            false => follow(&page.page_info, Page::Comments, next),
        }
    }

    fn add_reviews(&mut self, page: Nodes<Value>, next: &mut Vec<Page>) -> Result<(), Strange> {
        for review in read::<Vec<Written>>(&Value::from(page.nodes))? {
            let at = review.submitted_at.clone();
            self.add(review, at, ActivityKind::Review);
        }
        follow(&page.page_info, Page::Reviews, next)
    }

    fn add_threads(&mut self, page: Nodes<Value>, next: &mut Vec<Page>) -> Result<(), Strange> {
        for thread in read::<Vec<Discussion>>(&Value::from(page.nodes))? {
            self.add_inline(&thread.id, thread.comments, next)?;
        }
        follow(&page.page_info, Page::Threads, next)
    }

    fn add_inline(
        &mut self,
        thread: &str,
        page: Nodes<Value>,
        next: &mut Vec<Page>,
    ) -> Result<(), Strange> {
        for comment in read::<Vec<Written>>(&Value::from(page.nodes))? {
            let at = comment.published_at.clone();
            self.add(comment, at, ActivityKind::InlineComment);
        }
        let more = |cursor| Page::Thread(thread.to_owned(), cursor);
        follow(&page.page_info, more, next)
    }

    /// `at` is when it was first there for others. Before that, it does not count.
    fn add(&mut self, written: Written, at: Option<String>, kind: ActivityKind) {
        if let Some(at) = at {
            self.activity.push(Activity {
                id: written.id,
                kind,
                url: written.url,
                updated_at: Some(written.last_edited_at.unwrap_or(at)),
                message: None,
            });
        }
    }

    fn done(self) -> Option<Snapshot> {
        let mut status = self.standing?;
        status.checks = self.runs.into_values().map(|(_, check)| check).collect();
        status.checks_state = CheckState::of_all(&status.checks);
        Some(Snapshot {
            status,
            activity: self.activity,
        })
    }
}

/// Asks for the next page if there is one.
fn follow(
    info: &PageInfo,
    page: impl FnOnce(String) -> Page,
    next: &mut Vec<Page>,
) -> Result<(), Strange> {
    if info.has_next_page {
        let cursor = info.end_cursor.clone().filter(|cursor| !cursor.is_empty());
        next.push(page(cursor.ok_or(Strange)?));
    }
    Ok(())
}

fn connection(name: &str, fields: &str, after: Option<&str>, size: usize) -> String {
    let after = after.map_or(String::new(), |after| format!(", after: {}", json!(after)));
    format!(
        "{name}(first: {size}{after}) {{
    pageInfo {{ hasNextPage endCursor }}
    nodes {{ {fields} }}
  }}"
    )
}

/// The comments from the newest one on, with names as if they went forwards.
fn conversation(before: Option<&str>) -> String {
    let before = before.map_or(String::new(), |it| format!(", before: {}", json!(it)));
    format!(
        "comments(last: {PAGE}, orderBy: {{ field: UPDATED_AT, direction: ASC }}{before}) {{
    pageInfo {{ hasNextPage: hasPreviousPage endCursor: startCursor }}
    nodes {{ id url createdAt updatedAt lastEditedAt }}
  }}"
    )
}

fn threads(after: Option<&str>) -> String {
    let fields = format!("id {}", connection("comments", INLINE, None, 10));
    connection("reviewThreads", &fields, after, THREADS)
}

impl GitHub {
    async fn look_at(&self, host: &str, asked: &[AskedRequest]) -> Vec<Result<Snapshot, String>> {
        if let Err(why) = self.check_sign_in(host).await {
            return asked.iter().map(|_| Err(why.clone())).collect();
        }
        let place = Place {
            kind: HostKind::GitHub,
            folder: ".".into(),
            host: (!is_github(host)).then(|| host.to_owned()),
            origin: None,
        };
        let mut readings: Vec<_> = asked.iter().map(begin).collect();
        let mut pages: VecDeque<_> = (0..asked.len()).map(|at| (at, Page::First)).collect();
        while !pages.is_empty() {
            let pages_now = pages.drain(..pages.len().min(TOGETHER));
            let now: Vec<_> = pages_now.filter(|(at, _)| readings[*at].is_ok()).collect();
            let mut question = String::new();
            for (alias, (at, page)) in now.iter().enumerate() {
                if let Ok(reading) = &readings[*at] {
                    let _ = write!(question, "\nrequest{alias}: {}", reading.question(page));
                }
            }
            if question.is_empty() {
                continue;
            }
            let answer = self.parts(&place, &question).await;
            for (alias, (at, page)) in now.into_iter().enumerate() {
                let Ok(reading) = &mut readings[at] else {
                    continue;
                };
                let url = &asked[at].url;
                let next = match &answer {
                    Ok(parts) => {
                        let part = parts.get(&format!("request{alias}"));
                        let next = part.ok_or(Strange).and_then(|it| reading.accept(&page, it));
                        let is_new = |page: &Page| reading.asked.insert(page.clone());
                        // The same page again would never end.
                        let next = next.ok().filter(|next| next.iter().all(is_new));
                        next.ok_or_else(|| format!("Could not read {url}."))
                    }
                    Err(why) => Err(format!("Could not read {url}. {why}")),
                };
                match next {
                    Ok(next) => pages.extend(next.into_iter().map(|page| (at, page))),
                    Err(why) => readings[at] = Err(why),
                }
            }
        }
        let each = readings.into_iter().zip(asked);
        let done = each.map(|(reading, asked)| {
            let done = reading?.done();
            done.ok_or_else(|| format!("Could not read {}.", asked.url))
        });
        done.collect()
    }

    /// The parts of an answer that GitHub had no complaint about, by their names.
    async fn parts(&self, place: &Place, question: &str) -> Result<Map<String, Value>, String> {
        let heard = self.poll(place, "PaseoWatchedChangeRequests", question, "");
        let mut answer = heard.await.answer.map_err(|failure| match failure {
            Failure::Paused(until) => why(until),
            other => other.to_string(),
        })?;
        for error in answer.errors.as_array().into_iter().flatten() {
            let Some(alias) = error.pointer("/path/0").and_then(Value::as_str) else {
                return Err("GitHub could not complete the polling request.".into());
            };
            answer.data.remove(alias);
        }
        Ok(answer.data)
    }

    /// On the host of a company, `gh` has to have a sign-in of its own.
    async fn check_sign_in(&self, host: &str) -> Result<(), String> {
        if is_github(host) || locked(&self.watched_hosts).contains(host) {
            return Ok(());
        }
        let call = self.program.call(&user(host)).within(".");
        let call = TOKENS
            .into_iter()
            .fold(call, |call, name| call.with(name, ""));
        call.run().await.map_err(|failure| failure.to_string())?;
        locked(&self.watched_hosts).insert(host.to_owned());
        Ok(())
    }
}

fn why(until: Timestamp) -> String {
    format!("GitHub GraphQL polling paused until {until:.3}")
}

fn begin(asked: &AskedRequest) -> Result<Reading<'_>, String> {
    Ok(Reading {
        named: Named::read(&asked.url).ok_or(NO_URL)?,
        known: &asked.known,
        standing: None,
        rollup: String::new(),
        runs: IndexMap::new(),
        activity: vec![],
        known_since: None,
        asked: HashSet::new(),
    })
}

#[cfg(test)]
mod tests;
