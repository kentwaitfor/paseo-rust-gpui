//! Reads the checks of a commit. Some report from elsewhere, and Gitea runs others itself, which it calls actions.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use futures_util::try_join;
use paseo_core::pull_requests::{Check, CheckDetails, CheckResult, Output, Trait};
use paseo_core::remotes::Repository;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use url::{Origin, Url};

use super::{AskedCheck, Failure, Gitea, Manner, Place, path_of};
use crate::adapters::host_program::{moment, not_null};

/// Gitea gives no more than this at once, and some hosts give less.
pub(super) const PAGE: usize = 50;
pub(super) const MOST_PAGES: usize = 5;

/// Only to read addresses that name no host.
static NOWHERE: LazyLock<Url> =
    LazyLock::new(|| Url::parse("https://gitea.invalid").expect("this is an address"));

#[derive(Default, Deserialize)]
pub(super) struct Statuses {
    pub(super) statuses: Option<Vec<Status>>,
}

/// What somebody reported about a commit.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Status {
    pub(super) id: u64,
    pub(super) status: String,
    pub(super) target_url: Option<String>,
    pub(super) description: Option<String>,
    url: Option<String>,
    #[serde(default)]
    context: String,
}

/// A page of tasks or of runs. Each is read alone, so a strange one does not hide the others.
#[derive(Deserialize)]
pub(super) struct Page {
    pub(super) workflow_runs: Option<Vec<Value>>,
    #[serde(default, deserialize_with = "not_null")]
    pub(super) total_count: Option<usize>,
}

/// One job of an action.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Task {
    pub(super) id: u64,
    name: Option<String>,
    pub(super) head_sha: String,
    #[serde(default, deserialize_with = "not_null")]
    run_number: Option<u64>,
    display_title: Option<String>,
    pub(super) status: String,
    #[serde(default)]
    need_approval: bool,
    workflow_id: Option<String>,
    pub(super) url: Option<String>,
    created_at: Option<String>,
    run_started_at: Option<String>,
}

/// One start of an action.
#[derive(Debug, Deserialize)]
struct Run {
    #[serde(default, deserialize_with = "not_null")]
    id: Option<u64>,
    #[serde(default, deserialize_with = "not_null")]
    run_number: Option<u64>,
    #[serde(default, deserialize_with = "not_null")]
    index_in_repo: Option<u64>,
    #[serde(default, deserialize_with = "not_null")]
    head_sha: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    commit_sha: Option<String>,
    #[serde(default)]
    status: String,
    #[serde(default)]
    need_approval: bool,
    pull_requests: Option<Vec<Ends>>,
}

/// The two sides of the pull request of a run.
#[derive(Debug, Deserialize)]
struct Ends {
    #[serde(default, deserialize_with = "not_null")]
    head: Option<End>,
    #[serde(default, deserialize_with = "not_null")]
    base: Option<End>,
}

#[derive(Debug, Deserialize)]
struct End {
    repo: Option<Known>,
}

#[derive(Debug, Deserialize)]
struct Known {
    #[serde(default, deserialize_with = "not_null")]
    id: Option<u64>,
}

/// Where the checks are.
struct Commit<'a> {
    place: &'a Place,
    repository: &'a Repository,
    sha: &'a str,
    is_regular: bool,
}

impl Commit<'_> {
    fn path(&self, rest: &str) -> String {
        format!("{}/{rest}", path_of(Some(self.repository)))
    }

    /// How to ask for something that nobody shares.
    fn manner(&self) -> Manner {
        match self.is_regular {
            true => Manner::Regular,
            false => Manner::Plain,
        }
    }
}

impl Gitea {
    pub(super) async fn checks(
        &self,
        place: &Place,
        repository: &Repository,
        sha: &str,
    ) -> Result<Vec<Check>, Failure> {
        let commit = Commit {
            place,
            repository,
            sha,
            is_regular: true,
        };
        let (statuses, tasks) = try_join!(self.statuses(&commit), self.tasks(&commit))?;
        let held = match has_hidden_run(&statuses, &tasks) {
            true => held(optional(self.runs(&commit).await)?, sha),
            false => HashSet::new(),
        };
        Ok(combined(statuses, tasks, &held))
    }

    /// Statuses and tasks have numbers of their own, so one that is asked for can be either.
    pub(super) async fn check(
        &self,
        place: &Place,
        asked: &AskedCheck,
    ) -> Result<CheckDetails, Failure> {
        let missing =
            |what: &str| Failure::Useless(format!("Gitea getCheckDetails requires {what}"));
        let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        let (Some(owner), Some(name)) = (filled(&asked.owner), filled(&asked.name)) else {
            return Err(missing("repoOwner and repoName"));
        };
        let run = asked.workflow_run.or(asked.run);
        let run = run.ok_or_else(|| missing("a checkRunId or workflowRunId"))?;
        let number = asked.pull_request.map(u64::try_from).and_then(Result::ok);
        let sha = self.newest_commit(place, number).await?;
        let commit = Commit {
            place,
            repository: &Repository { owner, name },
            sha: &sha,
            is_regular: false,
        };
        let statuses = self.statuses(&commit).await?;
        let is_asked = |id: u64, asked: Option<i64>| i64::try_from(id).ok() == asked;
        let status = statuses.into_iter().find(|one| is_asked(one.id, asked.run));
        if let Some(status) = status {
            return Ok(status.details());
        }
        let tasks = self.tasks(&commit).await?;
        let task = tasks.into_iter().find(|one| is_asked(one.id, Some(run)));
        let task = task.map(Task::details);
        task.ok_or_else(|| Failure::Useless(format!("Gitea check {run} was not found")))
    }

    async fn statuses(&self, commit: &Commit<'_>) -> Result<Vec<Status>, Failure> {
        let path = commit.path(&format!("commits/{}/status", commit.sha));
        let found = self.get::<Statuses>(commit.place, commit.manner(), &path);
        Ok(optional(found.await)?.statuses.unwrap_or_default())
    }

    /// The last ones of each workflow.
    async fn tasks(&self, commit: &Commit<'_>) -> Result<Vec<Task>, Failure> {
        // The list is the same for all commits.
        let manner = match commit.is_regular {
            true => Manner::Shared,
            false => Manner::Plain,
        };
        let tasks = self.pages::<Task>(commit, manner, "tasks?").await;
        let mut tasks = optional(tasks)?;
        tasks.retain(|task| task.head_sha == commit.sha);
        let mut tasks = newest(tasks);
        if tasks.iter().any(Task::is_blocked) {
            let runs = optional(self.runs(commit).await)?;
            let runs = runs.iter().filter(|run| run.need_approval);
            let runs = runs.filter(|run| run.commit() == Some(commit.sha));
            let runs = runs.filter_map(|run| run.run_number.or(run.index_in_repo));
            let waiting: HashSet<u64> = runs.collect();
            for task in tasks.iter_mut().filter(|task| task.is_blocked()) {
                let number = task.run_number;
                task.need_approval |= number.is_some_and(|number| waiting.contains(&number));
            }
        }
        Ok(tasks)
    }

    async fn runs(&self, commit: &Commit<'_>) -> Result<Vec<Run>, Failure> {
        let what = format!("runs?head_sha={}&", commit.sha);
        self.pages(commit, commit.manner(), &what).await
    }

    /// A short page can have more after it, because a host can allow less at once than what was asked for.
    async fn pages<T: DeserializeOwned>(
        &self,
        commit: &Commit<'_>,
        manner: Manner,
        what: &str,
    ) -> Result<Vec<T>, Failure> {
        let mut all = vec![];
        for page in 1..=MOST_PAGES {
            let path = commit.path(&format!("actions/{what}limit={PAGE}&page={page}"));
            let found: Page = self.get(commit.place, manner, &path).await?;
            let some = found.workflow_runs.unwrap_or_default();
            let is_empty = some.is_empty();
            all.extend(some);
            if is_empty || found.total_count.is_some_and(|total| all.len() >= total) {
                break;
            }
        }
        let read = |one| serde_json::from_value(one).ok();
        Ok(all.into_iter().filter_map(read).collect())
    }
}

/// Many hosts have no actions, or do not show them. Then there are none, but other failures count.
fn optional<T: Default>(found: Result<T, Failure>) -> Result<T, Failure> {
    match found {
        Err(Failure::Refused { .. } | Failure::Unreadable { .. }) => Ok(T::default()),
        found => found,
    }
}

impl Status {
    pub(super) fn name(&self) -> String {
        match self.context.is_empty() {
            true => format!("status-{}", self.id),
            false => self.context.clone(),
        }
    }

    fn result(&self) -> CheckResult {
        match &*self.status.to_lowercase() {
            "success" => CheckResult::Success,
            // Gitea does not merge with a warning either.
            "failure" | "error" | "warning" => CheckResult::Failure,
            "skipped" => CheckResult::Skipped,
            _ => CheckResult::Pending,
        }
    }

    /// The run of an action that reported this.
    fn run(&self) -> Option<u64> {
        run_at(self.target_url.as_deref()?).map(|(run, _)| run)
    }

    fn check(self, held: &HashSet<u64>) -> Check {
        let is_held = self.run().is_some_and(|run| held.contains(&run));
        let is_warning = self.status.eq_ignore_ascii_case("warning");
        Check {
            name: self.name(),
            result: match is_held {
                true => CheckResult::Pending,
                false => self.result(),
            },
            traits: match () {
                () if is_held => vec![Trait::ActionRequired],
                () if is_warning => vec![Trait::Warning],
                () => vec![],
            },
            url: self.target_url,
            workflow: None,
            duration: None,
            run: Some(self.id),
            workflow_run: None,
        }
    }

    fn details(self) -> CheckDetails {
        let output = self.description.clone().map(|summary| Output {
            title: Some(self.context.clone()).filter(|title| !title.is_empty()),
            summary: Some(summary),
            text: None,
        });
        CheckDetails {
            run: self.id,
            workflow_run: None,
            name: self.name(),
            conclusion: Some(word(self.result()).into()),
            status: Some(self.status),
            url: self.target_url,
            details_url: self.url,
            output,
            annotations: vec![],
            failed_jobs: vec![],
            is_cut: false,
            pipeline: None,
        }
    }
}

fn word(result: CheckResult) -> &'static str {
    match result {
        CheckResult::Success => "success",
        CheckResult::Failure => "failure",
        CheckResult::Pending => "pending",
        CheckResult::Cancelled => "cancelled",
        CheckResult::Skipped => "skipped",
    }
}

/// What the jobs of one workflow have in common.
#[derive(PartialEq, Eq, Hash)]
enum Workflow {
    Id(String),
    /// Older hosts do not say the workflow, but a job keeps its name when it runs again.
    Name(String),
    Alone(Execution),
}

/// What the jobs of one start have in common.
#[derive(PartialEq, Eq, Hash)]
enum Execution {
    Number(u64),
    Run(u64),
    Url(String),
    Task(u64),
}

impl Task {
    fn is_blocked(&self) -> bool {
        self.status.eq_ignore_ascii_case("blocked")
    }

    pub(super) fn name(&self) -> String {
        let names = [&self.name, &self.display_title, &self.workflow_id];
        let name = names.into_iter().flatten().find(|name| !name.is_empty());
        name.cloned()
            .unwrap_or_else(|| format!("actions-{}", self.id))
    }

    fn run(&self) -> Option<u64> {
        run_at(self.url.as_deref()?).map(|(run, _)| run)
    }

    fn workflow(&self) -> Workflow {
        let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        if let Some(id) = filled(&self.workflow_id) {
            return Workflow::Id(id);
        }
        let name = filled(&self.name).or_else(|| filled(&self.display_title));
        name.map_or_else(|| Workflow::Alone(self.execution()), Workflow::Name)
    }

    fn execution(&self) -> Execution {
        if let Some(number) = self.run_number {
            return Execution::Number(number);
        }
        match (self.run(), &self.url) {
            (Some(run), _) => Execution::Run(run),
            (None, Some(url)) if !url.is_empty() => Execution::Url(url.clone()),
            _ => Execution::Task(self.id),
        }
    }

    /// The highest is the newest.
    fn recency(&self) -> (u64, i64, u64) {
        let at = self
            .created_at
            .as_deref()
            .or(self.run_started_at.as_deref());
        (self.run_number.unwrap_or(0), moment(at), self.id)
    }

    fn result(&self) -> CheckResult {
        match &*self.status.to_lowercase() {
            "success" => CheckResult::Success,
            "failure" | "failed" | "error" => CheckResult::Failure,
            "cancelled" | "canceled" => CheckResult::Cancelled,
            "skipped" => CheckResult::Skipped,
            _ => CheckResult::Pending,
        }
    }

    fn check(self) -> Check {
        Check {
            name: self.name(),
            result: self.result(),
            traits: match self.is_blocked() && self.need_approval {
                true => vec![Trait::ActionRequired],
                false => vec![],
            },
            url: self.url,
            workflow: None,
            duration: None,
            run: None,
            workflow_run: Some(self.id),
        }
    }

    fn details(self) -> CheckDetails {
        CheckDetails {
            run: self.id,
            workflow_run: Some(self.id),
            name: self.name(),
            conclusion: Some(word(self.result()).into()),
            status: Some(self.status),
            url: self.url.clone(),
            details_url: self.url,
            output: Some(Output {
                title: self
                    .display_title
                    .or(self.name)
                    .or(self.workflow_id.clone()),
                summary: self.workflow_id,
                text: None,
            }),
            annotations: vec![],
            failed_jobs: vec![],
            is_cut: false,
            pipeline: None,
        }
    }
}

impl Run {
    fn commit(&self) -> Option<&str> {
        self.head_sha.as_deref().or(self.commit_sha.as_deref())
    }

    /// Some hosts do not say that somebody has to allow it. Then a run for a fork that waits counts as one.
    fn is_held(&self) -> bool {
        let id = |end: &Option<End>| end.as_ref()?.repo.as_ref()?.id;
        let is_waiting = ["waiting", "blocked"]
            .iter()
            .any(|word| self.status.eq_ignore_ascii_case(word));
        let first = self.pull_requests.as_ref().and_then(|all| all.first());
        let ends = first.and_then(|ends| Some((id(&ends.head)?, id(&ends.base)?)));
        self.need_approval || is_waiting && ends.is_some_and(|(head, base)| head != base)
    }
}

/// The jobs of the last start of each workflow. Two of them can have the same name.
pub(super) fn newest(tasks: Vec<Task>) -> Vec<Task> {
    let mut last = HashMap::<Workflow, &Task>::new();
    for task in &tasks {
        let known = last.entry(task.workflow()).or_insert(task);
        if task.recency() > known.recency() {
            *known = task;
        }
    }
    let is_last = |task: &&Task| last[&task.workflow()].execution() == task.execution();
    tasks.iter().filter(is_last).cloned().collect()
}

/// The run in the address of a run or of one of its jobs, and whether it is that of a job.
fn run_at(address: &str) -> Option<(u64, bool)> {
    let url = NOWHERE.join(address).ok()?;
    let path = url.path();
    let path = path.strip_suffix('/').unwrap_or(path);
    let (rest, last) = path.rsplit_once('/')?;
    let number = |text: &str| {
        let is_number = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        is_number.then(|| text.parse::<u64>().ok()).flatten()
    };
    let last = number(last)?;
    if rest.ends_with("/actions/runs") {
        return Some((last, false));
    }
    let (rest, run) = rest.strip_suffix("/jobs")?.rsplit_once('/')?;
    rest.ends_with("/actions/runs")
        .then_some((number(run)?, true))
}

/// Whether something waits for a run that has no tasks. It can be one that somebody has to allow.
fn has_hidden_run(statuses: &[Status], tasks: &[Task]) -> bool {
    let known: HashSet<u64> = tasks.iter().filter_map(Task::run).collect();
    let is_hidden = |status: &Status| status.run().is_some_and(|run| !known.contains(&run));
    statuses
        .iter()
        .any(|status| status.result() == CheckResult::Pending && is_hidden(status))
}

/// The runs that somebody has to allow.
fn held(runs: Vec<Run>, sha: &str) -> HashSet<u64> {
    let runs = runs.iter().filter(|run| run.commit() == Some(sha));
    runs.filter(|run| run.is_held())
        .filter_map(|run| run.id)
        .collect()
}

fn combined(statuses: Vec<Status>, tasks: Vec<Task>, held: &HashSet<u64>) -> Vec<Check> {
    let runs: HashSet<u64> = tasks.iter().filter_map(Task::run).collect();
    let urls = tasks
        .iter()
        .filter_map(|task| Url::parse(task.url.as_deref()?).ok());
    let origins: HashSet<Origin> = urls.map(|url| url.origin()).collect();
    // Gitea also reports each job as a status, which would show it twice.
    let is_job = |status: &Status| {
        let address = status.target_url.as_deref().unwrap_or_default();
        let is_ours = NOWHERE.join(address).is_ok_and(|url| {
            let origin = url.origin();
            origin == NOWHERE.origin() || origins.contains(&origin)
        });
        is_ours && run_at(address).is_some_and(|(run, is_job)| is_job && runs.contains(&run))
    };
    let statuses = statuses.into_iter().filter(|status| !is_job(status));
    let mut checks: Vec<Check> = statuses.map(|status| status.check(held)).collect();
    let mut seen = HashSet::new();
    let tasks = tasks.into_iter().filter(|task| seen.insert(task.id));
    checks.extend(tasks.map(Task::check));
    checks
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const HOST: &str = "https://git.example.com/team/app";

    fn status(id: u64, status: &str, path: &str) -> Status {
        let url = format!("{HOST}{path}");
        let status = json!({ "id": id, "status": status, "target_url": url, "context": "ci" });
        serde_json::from_value(status).unwrap()
    }

    fn task(id: u64, more: Value) -> Task {
        let mut task = json!({ "id": id, "head_sha": "a", "status": "success" });
        let more = more.as_object().unwrap().clone();
        task.as_object_mut().unwrap().extend(more);
        serde_json::from_value(task).unwrap()
    }

    #[test]
    fn only_the_last_start_of_each_workflow_counts() {
        let of = |id, workflow: &str, run: u64| {
            task(id, json!({ "workflow_id": workflow, "run_number": run }))
        };
        let named = |id, at: &str| task(id, json!({ "name": "old", "created_at": at }));
        let tasks = vec![
            of(1, "ci", 4),
            of(2, "ci", 5),
            of(3, "ci", 5),
            of(4, "docs", 1),
            named(5, "2026-01-02T00:00:00Z"),
            named(6, "2026-01-01T00:00:00Z"),
            task(7, json!({})),
            task(8, json!({})),
        ];
        let left: Vec<u64> = newest(tasks).iter().map(|task| task.id).collect();
        assert_eq!(left, [2, 3, 4, 5, 7, 8]);
    }

    #[test]
    fn a_job_is_not_shown_twice() {
        let run = format!("{HOST}/actions/runs/9");
        let tasks = vec![task(1, json!({ "name": "build", "url": run }))];
        let mut elsewhere = status(4, "success", "");
        elsewhere.target_url = Some("https://ci.example.com/actions/runs/9/jobs/0".into());
        let mut relative = status(5, "success", "");
        relative.target_url = Some("/team/app/actions/runs/9/jobs/1".into());
        let statuses = vec![
            status(2, "success", "/actions/runs/9/jobs/0"),
            status(3, "success", "/actions/runs/8/jobs/0"),
            elsewhere,
            relative,
            status(6, "warning", "/actions/runs/9"),
        ];
        let checks = combined(statuses, tasks, &HashSet::new());
        let ids: Vec<_> = checks.iter().map(|it| (it.run, it.workflow_run)).collect();
        let expected = [
            (Some(3), None),
            (Some(4), None),
            (Some(6), None),
            (None, Some(1)),
        ];
        assert_eq!(ids, expected);
        assert_eq!(checks[2].traits, [Trait::Warning]);
        assert_eq!(checks[2].result, CheckResult::Failure);
    }

    #[test]
    fn a_run_for_a_fork_can_wait_for_somebody() {
        let run = |id: u64, sha: &str, status: &str, head: u64| {
            let ends =
                json!([{ "head": { "repo": { "id": head } }, "base": { "repo": { "id": 1 } } }]);
            let run = json!({ "id": id, "head_sha": sha, "status": status, "pull_requests": ends });
            serde_json::from_value(run).unwrap()
        };
        let allowed = json!({ "id": 5, "commit_sha": "a", "need_approval": true });
        let runs = vec![
            run(1, "a", "Waiting", 2),
            run(2, "a", "waiting", 1),
            run(3, "b", "waiting", 2),
            run(4, "a", "running", 2),
            serde_json::from_value(allowed).unwrap(),
        ];
        assert_eq!(held(runs, "a"), HashSet::from([1, 5]));
        let waits = status(2, "pending", "/actions/runs/7/jobs/0");
        assert!(has_hidden_run(std::slice::from_ref(&waits), &[]));
        let known = task(1, json!({ "url": format!("{HOST}/actions/runs/7") }));
        assert!(!has_hidden_run(std::slice::from_ref(&waits), &[known]));
        let check = waits.check(&HashSet::from([7]));
        assert_eq!(
            (check.result, check.traits),
            (CheckResult::Pending, vec![Trait::ActionRequired])
        );
    }

    #[test]
    fn a_run_is_known_by_its_address() {
        assert_eq!(run_at("/a/b/actions/runs/12"), Some((12, false)));
        assert_eq!(
            run_at("https://x.example.com/a/actions/runs/12/jobs/3/?a#b"),
            Some((12, true))
        );
        for other in [
            "",
            "/actions/runs/x",
            "/actions/runs/1/jobs",
            "/runs/1",
            "/actions/runs/1/a/2",
        ] {
            assert_eq!(run_at(other), None, "{other}");
        }
    }
}
