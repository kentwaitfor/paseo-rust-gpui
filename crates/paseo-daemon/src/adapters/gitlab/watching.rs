//! Looks at the merge requests that agents watch. Each look takes several questions.

use std::collections::HashSet;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use jiff::Timestamp;
use paseo_core::pull_requests::is_running;
use paseo_core::remotes::{ProjectPath, plain_host, plain_part};
use paseo_core::watches::{
    Activity, ActivityKind, Check, CheckState, Snapshot, State, Status as Standing,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use url::Url;

use super::{Failure, GitLab};
use crate::adapters::host_program::{says_any, web_address};
use crate::adapters::response::Response;
use crate::code_hosts::{AskedRequest, Pace, Pause, Watching};

const CLOUD: &str = "gitlab.com";
const PAGE: usize = 100;
/// The pages of a merge request that a browser shows below its address.
const TABS: [&str; 5] = ["diffs", "commits", "pipelines", "builds", "reports"];
const NO_URL: &str = "Enter a GitLab merge request URL.";

/// The parts of the address of a merge request.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Named {
    scheme: String,
    host: String,
    port: Option<u16>,
    project: String,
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
            "http" => host != CLOUD,
            _ => false,
        };
        if has_user || host.is_empty() || !is_allowed {
            return None;
        }
        let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
        let mut parts: Vec<_> = url
            .path()
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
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
        // Older addresses do not have this.
        if parts.last() == Some(&"-") {
            parts.pop();
        }
        if !word.eq_ignore_ascii_case("merge_requests") || parts.len() < 2 {
            return None;
        }
        let parts = parts
            .into_iter()
            .map(|part| plain_part(part).filter(|part| part != "-"));
        Some(Self {
            scheme: url.scheme().to_owned(),
            host,
            port: url.port(),
            project: parts.collect::<Option<Vec<_>>>()?.join("/"),
            number: number.unsigned_abs(),
        })
    }

    fn host_with_port(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }
}

impl Watching for GitLab {
    fn url(&self, address: &str) -> Result<String, String> {
        let named = Named::read(address).ok_or(NO_URL)?;
        let (scheme, host) = (&named.scheme, named.host_with_port());
        let Named {
            project, number, ..
        } = &named;
        Ok(format!(
            "{scheme}://{host}/{project}/-/merge_requests/{number}"
        ))
    }

    fn describe(&self, url: &str) -> String {
        let Some(named) = Named::read(url) else {
            return url.to_owned();
        };
        let Named {
            project, number, ..
        } = &named;
        match &*named.host_with_port() {
            CLOUD => format!("{project} !{number}"),
            host => format!("{host}/{project} !{number}"),
        }
    }

    fn host(&self, url: &str) -> String {
        Named::read(url).map_or(String::new(), |named| named.host_with_port())
    }

    fn pause(&self, host: &str) -> Option<Pause> {
        self.patience.pause(host)
    }

    fn pace(&self, host: &str) -> Pace {
        self.patience.pace(host)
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
                    self.patience.got_through(host);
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
    iid: u64,
    state: String,
    sha: Option<String>,
    diff_refs: Option<Commits>,
    web_url: String,
    target_project_id: Option<i64>,
    merged_at: Option<String>,
    head_pipeline: Option<Pipeline>,
}

#[derive(Deserialize)]
struct Commits {
    head_sha: Option<String>,
}

#[derive(Deserialize)]
struct Pipeline {
    id: i64,
    project_id: Option<i64>,
    status: String,
    web_url: Option<String>,
}

#[derive(Deserialize)]
struct Job {
    id: i64,
    name: String,
    status: String,
    #[serde(default)]
    allow_failure: bool,
    web_url: Option<String>,
}

#[derive(Deserialize)]
struct Discussion {
    #[serde(default)]
    notes: Vec<Note>,
}

#[derive(Deserialize)]
struct Note {
    id: i64,
    body: Option<String>,
    /// GitLab wrote it about something that somebody did.
    #[serde(default)]
    system: bool,
    #[serde(rename = "type")]
    kind: Option<String>,
    position: Option<Value>,
    author: Option<Author>,
}

#[derive(Deserialize)]
struct Author {
    username: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Approvals {
    approvals_required: Option<i64>,
    approvals_left: Option<i64>,
}

impl Request {
    /// The newest commit, or nothing.
    fn commit(&self) -> &str {
        let commit = self.sha.as_deref().filter(|sha| !sha.is_empty());
        let other = || self.diff_refs.as_ref()?.head_sha.as_deref();
        commit.or_else(other).unwrap_or_default()
    }

    fn state(&self) -> State {
        match &*self.state.to_lowercase() {
            // It is locked while GitLab merges it.
            "opened" | "locked" => State::Open,
            "merged" => State::Merged,
            _ if self.merged_at.is_some() => State::Merged,
            _ => State::Closed,
        }
    }
}

impl Pipeline {
    fn state(&self) -> CheckState {
        match &*self.status.to_lowercase() {
            "success" | "passed" => CheckState::Passed,
            "failed" => CheckState::Failed,
            "manual" => CheckState::Pending,
            other if is_running(other) => CheckState::Pending,
            _ => CheckState::Neutral,
        }
    }

    /// Stands in for the jobs if they do not show why the pipeline failed.
    fn failure(&self) -> Check {
        Check {
            id: format!("pipeline:{}", self.id),
            name: format!("Pipeline #{}", self.id),
            state: CheckState::Failed,
            url: web_address(self.web_url.clone()),
        }
    }
}

impl Job {
    /// `kind` is `job`, or `bridge` for one that starts another pipeline.
    fn check(self, kind: &str) -> Check {
        let state = match (&*self.status.to_lowercase(), self.allow_failure) {
            ("failed" | "manual", true) => CheckState::Neutral,
            ("failed", false) => CheckState::Failed,
            ("success" | "passed", _) => CheckState::Passed,
            ("manual", false) => CheckState::Pending,
            (other, _) if is_running(other) => CheckState::Pending,
            _ => CheckState::Neutral,
        };
        Check {
            id: format!("{kind}:{}", self.id),
            name: self.name,
            state,
            url: web_address(self.web_url),
        }
    }
}

/// A note of GitLab that somebody approved the merge request, or does not any more.
struct ApprovalNote {
    id: String,
    /// What happened, as a part of the message.
    what: &'static str,
    actor: Option<String>,
    url: String,
}

impl ApprovalNote {
    fn read(note: &Note, page: &str) -> Option<Self> {
        let body = note.body.as_deref()?.trim().to_lowercase();
        let starts = |all: &[&str]| all.iter().any(|start| body.starts_with(start));
        let what = if starts(&["approved this merge request"]) {
            "approved"
        } else if starts(&[
            "unapproved this merge request",
            "removed approval",
            "revoked approval",
        ]) {
            "approval removed"
        } else if starts(&["reset approvals"]) {
            "approvals reset"
        } else {
            return None;
        };
        let author = note.author.as_ref();
        let names = author
            .into_iter()
            .flat_map(|author| [&author.username, &author.name]);
        let mut names = names.flatten().map(|name| name.trim());
        let actor = names.find(|name| !name.is_empty());
        Some(Self {
            id: format!("approval-note:{}", note.id),
            what,
            actor: actor.map(|name| match name.starts_with('@') {
                true => name.to_owned(),
                false => format!("@{name}"),
            }),
            url: format!("{page}#note_{}", note.id),
        })
    }

    /// `count` is how many approvals there are, and how many it takes.
    fn activity(self, count: Option<(i64, i64)>) -> Activity {
        let Self {
            id,
            what,
            actor,
            url,
        } = self;
        let by = actor.map_or(String::new(), |actor| format!(" by {actor}"));
        let count = count.filter(|(_, required)| *required > 0);
        let count = count.map_or(String::new(), |(given, required)| {
            format!(" ({given}/{required} approvals)")
        });
        Activity {
            id,
            kind: ActivityKind::Approval,
            updated_at: None,
            message: Some(format!("Merge request {what}{by}{count}: {url}")),
            url,
        }
    }
}

/// One look at a merge request.
struct Look<'a> {
    gitlab: &'a GitLab,
    /// The host as it is in the address. Pauses are for this one.
    place: &'a str,
    /// The host under which `glab` knows the sign-in.
    host: String,
    named: &'a Named,
}

/// What a merge request is asked about by.
struct Paths {
    project: String,
    request: String,
}

impl Look<'_> {
    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<(T, Response), Failure> {
        let Self { gitlab, place, .. } = self;
        gitlab.patience.check(place)?;
        // `glab api` takes no port here, but the variable says it as well.
        let args = match self.host.contains(':') {
            true => vec!["api", "-i", path],
            false => vec!["api", "--hostname", &self.host, "-i", path],
        };
        let call = gitlab.program.call(&args).within(".");
        let ran = call.with("GITLAB_HOST", &self.host).run_whole().await;
        let stop = |response: &Response| {
            gitlab
                .patience
                .stop(place, response.free_again(Timestamp::now()))
        };
        let printed = match ran {
            Ok(printed) => printed,
            Err(failure) => {
                if let Failure::Refused { said, printed, .. } = &failure {
                    let response = Response::read(printed, "");
                    let words = ["429", "too many requests", "rate limit"];
                    let is_busy = match response.status {
                        Some(status) => status == 429,
                        None => says_any(&format!("{said}\n{printed}"), &words),
                    };
                    if is_busy {
                        return Err(stop(&response));
                    }
                }
                return Err(failure);
            }
        };
        let response = Response::read(&printed.answer, "");
        let said = match response.body.is_empty() {
            true => &printed.said,
            false => &response.body,
        };
        match response.status {
            Some(429) => return Err(stop(&response)),
            Some(401) => {
                return Err(Failure::SignedOut {
                    tool: gitlab.program.tool,
                    said: match said.is_empty() {
                        true => "401 Unauthorized".into(),
                        false => said.clone(),
                    },
                });
            }
            Some(status) if !(200..300).contains(&status) => {
                let said = format!("HTTP {status}: {said}");
                return Err(gitlab.program.refused(&args, said.trim(), &printed.answer));
            }
            _ => {}
        }
        if let Some(until) = response.wants_a_break(Timestamp::now()) {
            gitlab.patience.slow_down(place, until);
        }
        Ok((gitlab.program.read(&response.body, "")?, response))
    }

    /// Returns how many pages it were, too.
    async fn pages<T: DeserializeOwned>(&self, path: &str) -> Result<(Vec<T>, usize), Failure> {
        let mut all = vec![];
        let mut page = 1;
        let mut read = HashSet::from([page]);
        loop {
            let path = format!("{path}?per_page={PAGE}&page={page}");
            let (some, response) = self.get::<Vec<T>>(&path).await?;
            let is_full = some.len() >= PAGE;
            all.extend(some);
            page = match response.header("x-next-page") {
                Some("") => break,
                Some(next) => {
                    let next = next.parse::<usize>().ok();
                    let next = next.filter(|next| *next > 0 && !read.contains(next));
                    let wrong = "GitLab returned an invalid pagination header.";
                    next.ok_or_else(|| Failure::Useless(wrong.into()))?
                }
                None if is_full => page + 1,
                None => break,
            };
            read.insert(page);
        }
        Ok((all, read.len()))
    }

    async fn setting(&self, key: &str, more: &[(&'static str, &str)]) -> Result<String, Failure> {
        let args = ["config", "get", key, "--host", &self.host];
        let call = self.gitlab.program.call(&args).within(".");
        let call = call.with("GITLAB_HOST", &self.host);
        let call = more
            .iter()
            .fold(call, |call, (name, value)| call.with(name, value));
        call.run().await
    }

    /// Where GitLab is below the address of its host, without slashes around it.
    async fn folder(&self) -> Result<String, Failure> {
        if self.host == CLOUD {
            return Ok(String::new());
        }
        let folder = self.setting("subfolder", &[]).await?;
        let mut folder = folder.trim_matches('/').to_owned();
        if folder.is_empty() {
            let host = self.setting("api_host", &[]).await?;
            if !host.is_empty() {
                let host = match host.contains("://") {
                    true => host,
                    false => format!("https://{host}"),
                };
                let url = Url::parse(&host).map_err(|_| Failure::Useless("Invalid URL".into()))?;
                folder = url.path().trim_matches('/').to_owned();
            }
        }
        let parts = folder
            .split('/')
            .map(|part| plain_part(part).unwrap_or_else(|| part.into()));
        Ok(parts.collect::<Vec<_>>().join("/"))
    }

    async fn paths(&self) -> Result<Paths, Failure> {
        let folder = self.folder().await?;
        let whole = &*self.named.project;
        let below = whole
            .strip_prefix(&*folder)
            .and_then(|rest| rest.strip_prefix('/'));
        // A project is always in a group.
        let project = below.filter(|below| !folder.is_empty() && below.contains('/'));
        let project = ProjectPath::read(project.unwrap_or(whole));
        let project = project.map(|project| project.encoded()).unwrap_or_default();
        Ok(Paths {
            request: format!("projects/{project}/merge_requests/{}", self.named.number),
            project,
        })
    }

    /// Fails if the answer is about another merge request.
    async fn request(&self, paths: &Paths) -> Result<Request, Failure> {
        let (request, _) = self.get::<Request>(&paths.request).await?;
        if web_address(Some(request.web_url.clone())).is_none() {
            return Err(Failure::Unreadable {
                tool: self.gitlab.program.tool,
                why: "unexpected response format",
            });
        }
        let wrong = |why: &str| Err(Failure::Useless(why.into()));
        let Some(found) = Named::read(&request.web_url) else {
            return wrong(NO_URL);
        };
        let wanted = self.named;
        let (scheme, host) = (&found.scheme, found.host_with_port());
        if *scheme != wanted.scheme || host != wanted.host_with_port() {
            let what = "GitLab returned a merge request from a different web origin";
            return wrong(&format!("{what}: {scheme}://{host}"));
        }
        if found.project.to_lowercase() != wanted.project.to_lowercase() {
            return wrong("GitLab returned a merge request from a different project.");
        }
        if found.number != wanted.number || request.iid != u64::from(wanted.number) {
            return wrong("GitLab returned a different merge request number.");
        }
        Ok(request)
    }

    async fn checks(&self, paths: &Paths, request: &Request) -> Result<Vec<Check>, Failure> {
        let Some(pipeline) = &request.head_pipeline else {
            return Ok(vec![]);
        };
        let project = pipeline.project_id.or(request.target_project_id);
        let project = project.map_or_else(|| paths.project.clone(), |id| id.to_string());
        let path = format!("projects/{project}/pipelines/{}", pipeline.id);
        let has_failed = pipeline.state() == CheckState::Failed;
        let (jobs, pages) = match self.pages::<Job>(&format!("{path}/jobs")).await {
            Ok(jobs) => jobs,
            // Not everybody who sees the pipeline may see its jobs.
            Err(failure) if is_hidden(&failure) => {
                return Ok(has_failed.then(|| pipeline.failure()).into_iter().collect());
            }
            Err(failure) => return Err(failure),
        };
        let mut checks: Vec<_> = jobs.into_iter().map(|job| job.check("job")).collect();
        let shows_failure =
            |checks: &[Check]| checks.iter().any(|check| check.state == CheckState::Failed);
        let is_unexplained = has_failed && !shows_failure(&checks);
        if is_unexplained {
            match self.pages::<Job>(&format!("{path}/bridges")).await {
                Ok((jobs, _)) => checks.extend(jobs.into_iter().map(|job| job.check("bridge"))),
                Err(failure) if is_hidden(&failure) => {}
                Err(failure) => return Err(failure),
            }
            if !shows_failure(&checks) {
                checks.push(pipeline.failure());
            }
        }
        if pages > 1 || is_unexplained {
            let now = self.request(paths).await?;
            let same = now
                .head_pipeline
                .as_ref()
                .is_some_and(|now| now.id == pipeline.id && now.status == pipeline.status);
            if !same || now.commit() != request.commit() {
                let changed = "The merge request head or pipeline changed during pagination.";
                return Err(Failure::Useless(changed.into()));
            }
        }
        Ok(checks)
    }

    async fn activity(
        &self,
        paths: &Paths,
        page: &str,
        seen: &HashSet<String>,
    ) -> Result<Vec<Activity>, Failure> {
        let path = format!("{}/discussions", paths.request);
        let (discussions, _) = self.pages::<Discussion>(&path).await?;
        let (mut activity, mut approvals) = (vec![], vec![]);
        for note in discussions
            .into_iter()
            .flat_map(|discussion| discussion.notes)
        {
            if note.system {
                approvals.extend(ApprovalNote::read(&note, page));
                continue;
            }
            let is_inline = note.position.is_some() || note.kind.as_deref() == Some("DiffNote");
            let (word, kind) = match is_inline {
                true => ("inline", ActivityKind::InlineComment),
                false => ("comment", ActivityKind::Comment),
            };
            activity.push(Activity {
                id: format!("{word}:{}", note.id),
                kind,
                url: format!("{page}#note_{}", note.id),
                updated_at: None,
                message: None,
            });
        }
        let is_new = approvals.iter().any(|note| !seen.contains(&note.id));
        let count = match is_new {
            true => self.approvals(paths).await,
            false => None,
        };
        activity.extend(approvals.into_iter().map(|note| note.activity(count)));
        Ok(activity)
    }

    /// How many approvals there are, and how many it takes. The news is complete without that.
    async fn approvals(&self, paths: &Paths) -> Option<(i64, i64)> {
        let path = format!("{}/approvals", paths.request);
        let (approvals, _) = self.get::<Approvals>(&path).await.ok()?;
        let required = approvals.approvals_required?;
        Some(((required - approvals.approvals_left?).max(0), required))
    }
}

/// Whether the user may not see something, or it is not there.
fn is_hidden(failure: &Failure) -> bool {
    let Failure::Refused { printed, .. } = failure else {
        return false;
    };
    matches!(Response::read(printed, "").status, Some(403 | 404))
}

impl GitLab {
    async fn look_at(&self, place: &str, asked: &AskedRequest) -> Result<Snapshot, Failure> {
        let named = Named::read(&asked.url).ok_or_else(|| Failure::Useless(NO_URL.into()))?;
        let mut look = Look {
            gitlab: self,
            place,
            host: named.host_with_port(),
            named: &named,
        };
        // The user may have signed in on the host with its port or without it.
        if named.port.is_some() {
            let own = look.setting("api_host", &[("GITLAB_API_HOST", "")]).await?;
            if own.is_empty() {
                look.host.clone_from(&named.host);
            }
        }
        let begin = async |look: &Look<'_>| {
            let paths = look.paths().await?;
            let request = look.request(&paths).await?;
            Ok::<_, Failure>((paths, request))
        };
        let (paths, request) = match begin(&look).await {
            Err(failure)
                if look.host != named.host
                    && (matches!(failure, Failure::SignedOut { .. }) || is_hidden(&failure)) =>
            {
                look.host.clone_from(&named.host);
                begin(&look).await?
            }
            begun => begun?,
        };
        let commit = request.commit();
        if commit.is_empty() {
            let number = named.number;
            return Err(Failure::Useless(format!(
                "GitLab merge request !{number} did not include a head commit SHA."
            )));
        }
        let checks = look.checks(&paths, &request).await?;
        let activity = look.activity(&paths, &request.web_url, &asked.seen).await?;
        let pipeline = request.head_pipeline.as_ref();
        Ok(Snapshot {
            status: Standing {
                state: request.state(),
                head_sha: commit.to_owned(),
                checks_state: pipeline.map_or(CheckState::Neutral, Pipeline::state),
                checks,
                review_decision: None,
            },
            activity,
        })
    }
}

#[cfg(test)]
mod tests;
