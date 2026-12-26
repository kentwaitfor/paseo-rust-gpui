//! Looks at the pull requests that agents watch. Each look takes several questions.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join, join_all};
use jiff::Timestamp;
use paseo_core::remotes::{Repository, plain_host, plain_part};
use paseo_core::watches::{
    Activity, ActivityKind, Check, CheckState, Snapshot, State, Status as Standing,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::Semaphore;
use url::Url;

use super::checks::{MOST_PAGES, PAGE, Page, Status, Statuses, Task, newest};
use super::logins::login_at;
use super::{Failure, Gitea, LOGINS, path_of};
use crate::adapters::host_program::{not_null, web_address};
use crate::adapters::patience::Patience;
use crate::adapters::response::Response;
use crate::code_hosts::{AskedRequest, Pace, Pause, Watching};

const CLOUDS: [&str; 2] = ["gitea.com", "codeberg.org"];
/// The pages of a pull request that a browser shows below its address.
const TABS: [&str; 3] = ["commits", "files", "checks"];
const NO_URL: &str = "Enter a Gitea, Forgejo, or Codeberg pull request URL.";
/// The comments of so many reviews are read at the same time, for all pull requests together.
const REVIEWS_AT_ONCE: usize = 3;
/// How long the comments of a review count as read, because a changed one is not seen from outside.
const COMMENTS_LAST: Duration = Duration::from_secs(5 * 60);
/// Only so many runs are asked about their jobs.
const MOST_RUNS: usize = 5;

/// What the looks at watched pull requests remember.
pub struct Watched {
    patience: Patience,
    /// The comments on lines, by the address of the pull request and the number of the review.
    comments: Mutex<HashMap<String, HashMap<u64, Comments>>>,
    reviews: Semaphore,
}

impl Default for Watched {
    fn default() -> Self {
        Self {
            patience: Patience::default(),
            comments: Mutex::default(),
            reviews: Semaphore::new(REVIEWS_AT_ONCE),
        }
    }
}

#[derive(Clone)]
struct Comments {
    count: i64,
    read_at: Instant,
    items: Vec<Activity>,
}

/// The parts of the address of a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Named {
    scheme: String,
    host: String,
    port: Option<u16>,
    /// Where Gitea is below the address of its host. Empty, or it begins with a slash.
    folder: String,
    repository: Repository,
    number: u32,
}

impl Named {
    fn read(address: &str) -> Option<Self> {
        let address = address.trim();
        if address.contains(char::is_whitespace) {
            return None;
        }
        let url = Url::parse(address).ok()?;
        let has_user =
            !url.username().is_empty() || url.password().is_some_and(|it| !it.is_empty());
        let host = plain_host(url.host_str()?);
        let is_allowed = match url.scheme() {
            "https" => true,
            "http" => !CLOUDS.contains(&&*host),
            _ => false,
        };
        if has_user || host.is_empty() || !is_allowed {
            return None;
        }
        let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
        let parts = url.path().split('/').filter(|part| !part.is_empty());
        let mut parts: Vec<_> = parts.collect();
        if let [_, _, .., number, tab] = parts[..]
            && parts.len() >= 5
            && digits(number)
            && TABS.contains(&&*tab.to_ascii_lowercase())
        {
            parts.pop();
        }
        let number = parts.pop().filter(|number| digits(number))?;
        let number = number.parse::<i32>().ok().filter(|number| *number > 0)?;
        let word = parts.pop()?;
        let (name, owner) = (parts.pop()?, parts.pop()?);
        if !word.eq_ignore_ascii_case("pulls") {
            return None;
        }
        Some(Self {
            scheme: url.scheme().to_owned(),
            host,
            port: url.port(),
            folder: parts.iter().map(|part| format!("/{part}")).collect(),
            repository: Repository {
                owner: plain_part(owner)?,
                name: plain_part(name)?,
            },
            number: number.unsigned_abs(),
        })
    }

    fn host_with_port(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }

    fn origin(&self) -> String {
        format!("{}://{}", self.scheme, self.host_with_port())
    }

    /// The address of Gitea itself.
    fn base(&self) -> String {
        format!("{}{}", self.origin(), self.folder)
    }

    fn is_same_as(&self, other: &Self) -> bool {
        let lower = |one: &Self| {
            let Repository { owner, name } = &one.repository;
            (owner.to_lowercase(), name.to_lowercase())
        };
        self.base() == other.base() && lower(self) == lower(other) && self.number == other.number
    }
}

impl Watching for Gitea {
    fn url(&self, address: &str) -> Result<String, String> {
        let named = Named::read(address).ok_or(NO_URL)?;
        let Repository { owner, name } = &named.repository;
        let (owner, name) = (owner.to_lowercase(), name.to_lowercase());
        Ok(format!(
            "{}/{owner}/{name}/pulls/{}",
            named.base(),
            named.number
        ))
    }

    fn describe(&self, url: &str) -> String {
        let Some(named) = Named::read(url) else {
            return url.to_owned();
        };
        let Named {
            host,
            port,
            folder,
            repository,
            number,
            ..
        } = &named;
        let is_cloud = port.is_none() && folder.is_empty() && CLOUDS.contains(&&**host);
        match is_cloud {
            true => format!("{repository} #{number}"),
            false => format!("{}{folder}/{repository} #{number}", named.host_with_port()),
        }
    }

    fn host(&self, url: &str) -> String {
        Named::read(url).map_or(String::new(), |named| named.origin())
    }

    fn pause(&self, host: &str) -> Option<Pause> {
        self.watched.patience.pause(host)
    }

    fn pace(&self, host: &str) -> Pace {
        self.watched.patience.pace(host)
    }

    fn look<'a>(
        &'a self,
        host: &'a str,
        asked: &'a [AskedRequest],
    ) -> BoxFuture<'a, Vec<Result<Snapshot, Failure>>> {
        async move {
            let mut all = vec![];
            for one in asked {
                let looked = self.look_at(host, one).await;
                if looked.is_ok() {
                    self.watched.patience.got_through(host);
                }
                all.push(looked);
            }
            all
        }
        .boxed()
    }
}

#[derive(Deserialize)]
struct Request {
    number: u64,
    state: String,
    #[serde(default, deserialize_with = "not_null")]
    merged: Option<bool>,
    merged_at: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    html_url: Option<String>,
    head: Head,
}

#[derive(Deserialize)]
struct Head {
    sha: String,
}

impl Request {
    fn state(&self) -> State {
        match &*self.state.to_lowercase() {
            _ if self.merged == Some(true) || self.merged_at.is_some() => State::Merged,
            "open" => State::Open,
            "merged" => State::Merged,
            _ => State::Closed,
        }
    }
}

#[derive(Deserialize)]
struct Comment {
    id: u64,
    #[serde(default, deserialize_with = "not_null")]
    html_url: Option<String>,
    #[serde(default, rename = "type", deserialize_with = "not_null")]
    kind: Option<String>,
}

/// A comment on a line of the changes.
#[derive(Deserialize)]
struct LineComment {
    id: u64,
    #[serde(default, deserialize_with = "not_null")]
    html_url: Option<String>,
}

#[derive(Deserialize)]
struct Review {
    id: u64,
    state: String,
    #[serde(default, deserialize_with = "not_null")]
    comments_count: Option<i64>,
    #[serde(default, deserialize_with = "not_null")]
    html_url: Option<String>,
}

impl Review {
    /// Others only see it once it is sent.
    fn is_sent(&self) -> bool {
        let state = self.state.trim().to_uppercase();
        state != "PENDING" && state != "REQUEST_REVIEW"
    }

    fn count(&self) -> i64 {
        self.comments_count.unwrap_or(0)
    }
}

#[derive(Debug, Clone, Deserialize)]
struct Job {
    id: u64,
    name: String,
    status: String,
    conclusion: Option<String>,
    html_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Jobs {
    Page {
        jobs: Option<Vec<Job>>,
        total_count: usize,
    },
    /// Forgejo gives all at once.
    All(Vec<Job>),
}

/// The address of a run of an action.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RunAt {
    path: String,
    id: String,
    /// The whole address of one of its jobs, if it was for that.
    job: Option<String>,
}

impl RunAt {
    /// `None` if it is not on the same host, or something else.
    fn read(address: Option<&str>, origin: &str) -> Option<Self> {
        let address = address.filter(|address| !address.is_empty())?;
        let url = Url::parse(origin).ok()?.join(address).ok()?;
        if url.origin().ascii_serialization() != origin {
            return None;
        }
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|it| it.is_ascii_digit());
        let whole = url.path();
        let whole = whole.strip_suffix('/').unwrap_or(whole);
        let of_job = whole
            .rsplit_once('/')
            .filter(|(_, job)| digits(job))
            .and_then(|(rest, _)| rest.strip_suffix("/jobs"));
        let of_run = |path: &str| {
            let (rest, id) = path.rsplit_once('/')?;
            let is_run = digits(id) && rest.ends_with("/actions/runs");
            is_run.then(|| (path.to_owned(), id.to_owned()))
        };
        if let Some((path, id)) = of_job.and_then(of_run) {
            let job = Some(format!("{origin}{whole}"));
            return Some(Self { path, id, job });
        }
        let (path, id) = of_run(whole)?;
        Some(Self {
            path,
            id,
            job: None,
        })
    }
}

fn of_status(word: &str) -> CheckState {
    match &*word.to_lowercase() {
        "success" => CheckState::Passed,
        "failure" | "error" | "warning" => CheckState::Failed,
        "pending" | "running" => CheckState::Pending,
        _ => CheckState::Neutral,
    }
}

fn of_action(word: &str) -> CheckState {
    match &*word.to_lowercase() {
        "success" => CheckState::Passed,
        "failure" | "failed" | "error" => CheckState::Failed,
        "cancelled" | "canceled" | "skipped" => CheckState::Neutral,
        _ => CheckState::Pending,
    }
}

/// A job that somebody stopped has the status of one that failed. Only the words tell.
fn was_stopped(status: &Status) -> bool {
    let words = status.description.as_deref().unwrap_or_default();
    words == "Has been cancelled" || words.starts_with("Canceled after ")
}

/// Statuses, jobs and tasks can be about the same thing. What is told most exactly counts.
fn combined(
    statuses: Vec<Status>,
    tasks: Vec<Task>,
    runs: Vec<(String, Vec<Job>)>,
    origin: &str,
) -> Vec<Check> {
    let known: HashSet<String> = runs.iter().map(|(path, _)| path.clone()).collect();
    let jobs: Vec<Job> = runs.into_iter().flat_map(|(_, jobs)| jobs).collect();
    let job_at = |address: &Option<String>| RunAt::read(address.as_deref(), origin)?.job;
    let covered: HashSet<String> = jobs
        .iter()
        .filter_map(|job| job_at(&job.html_url))
        .collect();
    let mut checks = vec![];
    for status in statuses {
        let job = job_at(&status.target_url);
        if job.as_ref().is_some_and(|job| covered.contains(job)) {
            continue;
        }
        checks.push(Check {
            id: format!("status:{}", status.id),
            name: status.name(),
            state: match job.is_some() && was_stopped(&status) {
                true => CheckState::Neutral,
                false => of_status(&status.status),
            },
            url: web_address(status.target_url),
        });
    }
    checks.extend(jobs.into_iter().map(|job| {
        let end = job.conclusion.filter(|end| !end.is_empty());
        Check {
            id: format!("action-job:{}", job.id),
            name: job.name,
            state: of_action(&end.unwrap_or(job.status)),
            url: web_address(job.html_url),
        }
    }));
    let mut seen = HashSet::new();
    for task in tasks {
        let run = RunAt::read(task.url.as_deref(), origin);
        if run.is_some_and(|run| known.contains(&run.path)) || !seen.insert(task.id) {
            continue;
        }
        checks.push(Check {
            id: format!("action:{}", task.id),
            name: task.name(),
            state: of_action(&task.status),
            url: web_address(task.url),
        });
    }
    checks
}

/// Checks that only were skipped or stopped do not make the whole pass.
fn all_together(checks: &[Check]) -> CheckState {
    let has_any = checks
        .iter()
        .any(|check| check.state != CheckState::Neutral);
    match has_any {
        true => CheckState::of_all(checks),
        false => CheckState::Neutral,
    }
}

/// Why Gitea did not answer a question.
enum NoAnswer {
    Status(u16, String),
    Failed(Failure),
}

impl NoAnswer {
    /// Many hosts have no actions, or do not show them.
    fn is_missing(&self) -> bool {
        matches!(self, Self::Status(403 | 404 | 501, _))
    }
}

impl From<Failure> for NoAnswer {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

impl From<NoAnswer> for Failure {
    fn from(why: NoAnswer) -> Self {
        match why {
            NoAnswer::Status(_, why) => Self::Useless(why),
            NoAnswer::Failed(failure) => failure,
        }
    }
}

fn useless(why: &str) -> NoAnswer {
    NoAnswer::Failed(Failure::Useless(why.into()))
}

/// One look at a pull request.
struct Look<'a> {
    gitea: &'a Gitea,
    /// Pauses are for this one.
    origin: &'a str,
    /// The name under which `tea` knows the sign-in.
    login: String,
    named: &'a Named,
    /// As agents know it.
    url: &'a str,
    /// The first question that failed ends the look.
    failed: Mutex<Option<NoAnswer>>,
    goes_on: AtomicBool,
}

impl Look<'_> {
    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<(T, Response), NoAnswer> {
        let Self { gitea, origin, .. } = self;
        let patience = &gitea.watched.patience;
        if !self.goes_on.load(Ordering::Relaxed) {
            return Err(useless("Change request observation ended"));
        }
        patience.check(origin)?;
        let args = ["api", "--login", &self.login, "-i", path];
        let printed = gitea.program.call(&args).within(".").run_whole().await?;
        // `tea` also succeeds if the host has only an error to say.
        let response = Response::read(&printed.answer, &printed.said);
        let now = Timestamp::now();
        match response.status {
            None => {
                let said = "tea api -i did not return an HTTP status line";
                return Err(gitea.program.refused(&args, said, &printed.answer).into());
            }
            Some(429) => return Err(patience.stop(origin, response.free_again(now)).into()),
            Some(401) => {
                let said = match response.body.is_empty() {
                    true => "401 Unauthorized".into(),
                    false => response.body,
                };
                let tool = gitea.program.tool;
                return Err(Failure::SignedOut { tool, said }.into());
            }
            Some(status) if !(200..300).contains(&status) => {
                let body = &response.body;
                let said = format!("Gitea API returned HTTP {status} for {path}: {body}");
                return Err(NoAnswer::Status(status, said.trim().to_owned()));
            }
            Some(_) => {}
        }
        if let Some(until) = response.wants_a_break(now) {
            patience.slow_down(origin, until);
        }
        Ok((gitea.program.read(&response.body, "")?, response))
    }

    /// Runs one of several questions. After a failure, no other one begins, but those that have begun are waited for,
    /// because the host can still say with them that it wants to be left alone.
    async fn beside<T>(&self, read: impl Future<Output = Result<T, NoAnswer>>) -> Option<T> {
        match read.await {
            Ok(found) => Some(found),
            Err(why) => {
                self.goes_on.store(false, Ordering::Relaxed);
                self.first_failure().get_or_insert(why);
                None
            }
        }
    }

    fn first_failure(&self) -> std::sync::MutexGuard<'_, Option<NoAnswer>> {
        // Every change is a single step.
        self.failed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn why(&self) -> NoAnswer {
        let first = self.first_failure().take();
        first.unwrap_or_else(|| useless("Change request observation ended"))
    }

    async fn both<A, B>(
        &self,
        one: impl Future<Output = Result<A, NoAnswer>>,
        other: impl Future<Output = Result<B, NoAnswer>>,
    ) -> Result<(A, B), NoAnswer> {
        let (one, other) = join(self.beside(one), self.beside(other)).await;
        one.zip(other).ok_or_else(|| self.why())
    }

    fn path(&self, rest: &str) -> String {
        format!("{}/{rest}", path_of(Some(&self.named.repository)))
    }

    fn request_path(&self) -> String {
        self.path(&format!("pulls/{}", self.named.number))
    }

    /// All of a list. A host can give less at once than what was asked for.
    async fn pages<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>, NoAnswer> {
        let mut all = vec![];
        let mut longest = 1;
        for page in 1.. {
            let path = format!("{path}?page={page}&limit={PAGE}");
            let (some, response) = self.get::<Vec<T>>(&path).await?;
            let count = some.len();
            all.extend(some);
            let has_more = match (response.header("link"), total(&response)) {
                (Some(link), _) => has_next(link),
                (None, Some(total)) => {
                    // Reviews that are not sent count too, but are not shown.
                    longest = longest.max(count);
                    page * longest < total
                }
                (None, None) => count >= PAGE,
            };
            if !has_more {
                break;
            }
        }
        Ok(all)
    }

    /// Returns how many pages it were, too.
    async fn statuses(&self, commit: &str) -> Result<(Vec<Status>, usize), NoAnswer> {
        let mut all: Vec<Status> = vec![];
        let mut seen = HashSet::new();
        let mut page = 1;
        loop {
            let path = format!("commits/{commit}/status?limit={PAGE}&page={page}");
            let (some, response) = self.get::<Statuses>(&self.path(&path)).await?;
            let some = some.statuses.unwrap_or_default();
            let count = some.len();
            for status in some {
                if !seen.insert(status.id) {
                    let why = "Gitea commit status pages overlap. Retry the poll.";
                    return Err(useless(why));
                }
                all.push(status);
            }
            let has_more = match total(&response) {
                Some(total) => all.len() < total,
                None => count >= PAGE || response.header("link").is_some_and(has_next),
            };
            if count == 0 || !has_more {
                return Ok((all, page));
            }
            page += 1;
        }
    }

    /// The newest tasks of the whole repository, and how many pages it were.
    async fn tasks(&self) -> Result<(Vec<Value>, usize), NoAnswer> {
        let mut all = vec![];
        for page in 1..=MOST_PAGES {
            let path = self.path(&format!("actions/tasks?limit={PAGE}&page={page}"));
            let found = match self.get::<Page>(&path).await {
                Ok((found, _)) => found,
                Err(why) if page == 1 && why.is_missing() => return Ok((vec![], 0)),
                Err(why) => return Err(why),
            };
            let some = found.workflow_runs.unwrap_or_default();
            let is_empty = some.is_empty();
            all.extend(some);
            if is_empty || found.total_count.is_some_and(|total| all.len() >= total) {
                return Ok((all, page));
            }
        }
        Ok((all, MOST_PAGES))
    }

    /// The jobs of the runs that both a status and a task are about, by the paths of the runs. A status tells the job
    /// and a task only the run, so nothing else can tell whether they are about the same.
    async fn jobs(
        &self,
        statuses: &[Status],
        tasks: &[Task],
    ) -> Result<Vec<(String, Vec<Job>)>, NoAnswer> {
        let at = |address: &Option<String>| RunAt::read(address.as_deref(), self.origin);
        let of_jobs = statuses.iter().filter_map(|one| at(&one.target_url));
        let of_jobs = of_jobs.filter(|run| run.job.is_some());
        let of_jobs: HashSet<_> = of_jobs.map(|run| run.path).collect();
        let mut runs: Vec<RunAt> = vec![];
        for run in tasks.iter().filter_map(|task| at(&task.url)) {
            if of_jobs.contains(&run.path) && runs.iter().all(|known| known.path != run.path) {
                runs.push(run);
            }
        }
        let mut found = vec![];
        for run in runs.into_iter().take(MOST_RUNS) {
            if let Some(jobs) = self.jobs_of(&run).await? {
                found.push((run.path, jobs));
            }
        }
        Ok(found)
    }

    /// `None` if they are not certainly all of this run.
    async fn jobs_of(&self, run: &RunAt) -> Result<Option<Vec<Job>>, NoAnswer> {
        let mut all: Vec<Job> = vec![];
        for page in 1..=MOST_PAGES {
            let path = format!("actions/runs/{}/jobs?limit={PAGE}&page={page}", run.id);
            let found = match self.get::<Jobs>(&self.path(&path)).await {
                Ok((found, _)) => found,
                Err(why) if page == 1 && why.is_missing() => return Ok(None),
                Err(why) => return Err(why),
            };
            let (jobs, total) = match found {
                Jobs::Page { jobs, total_count } => (jobs.unwrap_or_default(), total_count),
                Jobs::All(jobs) => {
                    let count = jobs.len();
                    (jobs, count)
                }
            };
            // The number in the address and the one in the API are not the same in some versions.
            let is_of_run = |job: &Job| {
                let at = RunAt::read(job.html_url.as_deref(), self.origin);
                at.is_some_and(|at| at.path == run.path)
            };
            if jobs.is_empty() || !jobs.iter().all(is_of_run) {
                return Ok(None);
            }
            for job in jobs {
                match all.iter_mut().find(|known| known.id == job.id) {
                    Some(known) => *known = job,
                    None => all.push(job),
                }
            }
            if all.len() >= total {
                return Ok(Some(all));
            }
        }
        Ok(None)
    }

    async fn checks(&self, commit: &str) -> Result<Vec<Check>, NoAnswer> {
        let both = self.both(self.statuses(commit), self.tasks());
        let ((statuses, status_pages), (tasks, task_pages)) = both.await?;
        // Each is read alone, so a strange one does not hide the others.
        let tasks = tasks.into_iter();
        let tasks = tasks.filter_map(|task| serde_json::from_value::<Task>(task).ok());
        let tasks = newest(tasks.filter(|task| task.head_sha == commit).collect());
        let runs = self.jobs(&statuses, &tasks).await?;
        if status_pages > 1 || task_pages > 1 || !runs.is_empty() {
            let (now, _) = self.get::<Request>(&self.request_path()).await?;
            if now.head.sha != commit {
                return Err(useless("The pull request head changed during pagination."));
            }
        }
        Ok(combined(statuses, tasks, runs, self.origin))
    }

    /// `page` is the address of the pull request for browsers. `is_last` is for the last look at it.
    async fn activity(
        &self,
        page: &str,
        is_last: bool,
        seen: &HashSet<String>,
    ) -> Result<Vec<Activity>, NoAnswer> {
        let number = self.named.number;
        let comments = self.path(&format!("issues/{number}/comments"));
        let reviews = format!("{}/reviews", self.request_path());
        let both = self.both(
            self.pages::<Comment>(&comments),
            self.pages::<Review>(&reviews),
        );
        let (comments, mut reviews) = both.await?;
        reviews.retain(Review::is_sent);
        let done = |id: String, kind: ActivityKind, url: Option<String>, part: String| Activity {
            id,
            kind,
            url: url
                .filter(|url| !url.is_empty())
                .unwrap_or_else(|| format!("{page}#{part}")),
            updated_at: None,
            message: None,
        };
        let is_comment = |one: &Comment| one.kind.as_deref().is_none_or(|kind| kind == "comment");
        let mut activity: Vec<_> = comments
            .into_iter()
            .filter(is_comment)
            .map(|Comment { id, html_url, .. }| {
                let part = format!("issuecomment-{id}");
                done(
                    format!("comment:{id}"),
                    ActivityKind::Comment,
                    html_url,
                    part,
                )
            })
            .collect();
        activity.extend(reviews.iter().map(|review| {
            let id = review.id;
            let part = format!("pullrequestreview-{id}");
            let url = review.html_url.clone();
            done(format!("review:{id}"), ActivityKind::Review, url, part)
        }));

        reviews.retain(|review| review.count() > 0);
        let known = self.gitea.watched.comments_of(self.url);
        let is_known = |review: &&Review| {
            known.get(&review.id).is_some_and(|known| {
                !is_last
                    && known.count == review.count()
                    && known.items.iter().all(|item| seen.contains(&item.id))
            })
        };
        let unread = reviews.iter().filter(|review| !is_known(review));
        let read = unread.map(|review| {
            self.beside(async {
                // It is never closed.
                let _turn = self.gitea.watched.reviews.acquire().await;
                let path = format!("{}/reviews/{}/comments", self.request_path(), review.id);
                let (comments, _) = self.get::<Vec<LineComment>>(&path).await?;
                let items = comments.into_iter().map(|LineComment { id, html_url }| {
                    let part = format!("issuecomment-{id}");
                    let kind = ActivityKind::InlineComment;
                    done(format!("inline:{id}"), kind, html_url, part)
                });
                let comments = Comments {
                    count: review.count(),
                    read_at: Instant::now(),
                    items: items.collect(),
                };
                Ok((review.id, comments))
            })
        });
        let read: Option<Vec<_>> = join_all(read).await.into_iter().collect();
        let read = read.ok_or_else(|| self.why())?;
        let known = self.gitea.watched.remember(self.url, read);
        let of_reviews = reviews.iter().filter_map(|review| known.get(&review.id));
        activity.extend(of_reviews.flat_map(|known| known.items.clone()));
        Ok(activity)
    }
}

impl Watched {
    /// What is known of the reviews of a pull request, as long as it counts.
    fn comments_of(&self, url: &str) -> HashMap<u64, Comments> {
        let mut all = self.comments.lock().unwrap_or_else(PoisonError::into_inner);
        // Those of pull requests that nobody watches any more go with it.
        for known in all.values_mut() {
            known.retain(|_, comments| comments.read_at.elapsed() < COMMENTS_LAST);
        }
        all.retain(|_, known| !known.is_empty());
        all.get(url).cloned().unwrap_or_default()
    }

    /// Returns all that is known then.
    fn remember(&self, url: &str, read: Vec<(u64, Comments)>) -> HashMap<u64, Comments> {
        let mut all = self.comments.lock().unwrap_or_else(PoisonError::into_inner);
        let known = all.entry(url.to_owned()).or_default();
        known.extend(read);
        known.clone()
    }
}

fn total(response: &Response) -> Option<usize> {
    response.header("x-total-count")?.parse().ok()
}

/// Whether a `Link` header names a next page.
fn has_next(link: &str) -> bool {
    let link = link.to_lowercase();
    let next = ["rel=next", "rel=\"next", "rel='next"];
    next.iter().any(|next| link.contains(next))
}

impl Gitea {
    async fn look_at(&self, origin: &str, asked: &AskedRequest) -> Result<Snapshot, Failure> {
        let named = Named::read(&asked.url).ok_or_else(|| Failure::Useless(NO_URL.into()))?;
        let logins = self.program.call(&LOGINS).within(".").run().await?;
        let base = named.base();
        let login = login_at(&logins, &base).ok_or_else(|| Failure::SignedOut {
            tool: self.program.tool,
            said: format!("No tea login configured for {base}"),
        })?;
        let look = Look {
            gitea: self,
            origin,
            login,
            named: &named,
            url: &asked.url,
            failed: Mutex::default(),
            goes_on: AtomicBool::new(true),
        };
        let (request, _) = look.get::<Request>(&look.request_path()).await?;
        let (number, commit) = (named.number, &request.head.sha);
        if commit.is_empty() {
            return Err(Failure::Useless(format!(
                "Gitea pull request #{number} did not include a head commit SHA."
            )));
        }
        let page = request.html_url.as_deref().filter(|url| !url.is_empty());
        let page = page.unwrap_or(&asked.url);
        let found = Named::read(page).ok_or_else(|| Failure::Useless(NO_URL.into()))?;
        if !found.is_same_as(&named) || request.number != u64::from(number) {
            let why = "Tea returned a pull request that does not match the watch URL.";
            return Err(Failure::Useless(why.into()));
        }
        let checks = look.checks(commit).await?;
        let state = request.state();
        let is_last = state != State::Open;
        let activity = look.activity(page, is_last, &asked.seen).await?;
        Ok(Snapshot {
            status: Standing {
                state,
                head_sha: commit.clone(),
                checks_state: all_together(&checks),
                checks,
                review_decision: None,
            },
            activity,
        })
    }
}

#[cfg(test)]
mod tests;
