//! Reads what a check says about itself, with the ends of the logs of its failed jobs.

use std::sync::{Mutex, PoisonError};

use paseo_core::pull_requests::{Annotation, CheckDetails, Job, LogEnd, Output};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

use super::reading::lenient;
use super::{AskedCheck, Failure, GitHub, Place};

const MOST_ANNOTATIONS: usize = 20;
const MOST_JOBS: usize = 100;
/// How many logs are kept. A job that is done does not write anymore.
const MOST_LOGS: usize = 128;

/// The logs of jobs that are done. The last ones that somebody wanted are at the end.
#[derive(Default)]
pub struct Logs(Mutex<Vec<(Done, LogEnd)>>);

/// The run of a job, and when it was done.
type Done = (u64, Option<String>);

impl Logs {
    fn find(&self, job: &Job) -> Option<LogEnd> {
        let mut logs = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let is_it = |(id, at): &Done| *id == job.id && *at == job.completed_at;
        let place = logs.iter().position(|(key, _)| is_it(key))?;
        let found = logs.remove(place);
        let end = found.1.clone();
        logs.push(found);
        Some(end)
    }

    fn keep(&self, job: &Job, end: LogEnd) {
        let mut logs = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (job.id, job.completed_at.clone());
        logs.retain(|(other, _)| *other != key);
        logs.push((key, end));
        let extra = logs.len().saturating_sub(MOST_LOGS);
        logs.drain(..extra);
    }
}

/// What makes a question about a check the same one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Asked {
    /// The path of the repository, as the client names it.
    repository: String,
    run: i64,
    workflow_run: Option<i64>,
}

impl Asked {
    pub fn read(asked: &AskedCheck) -> Result<Self, Failure> {
        let missing =
            |what: &str| Failure::Useless(format!("GitHub getCheckDetails requires {what}"));
        let filled = |name: &Option<String>| name.clone().filter(|name| !name.is_empty());
        let named = filled(&asked.owner).zip(filled(&asked.name));
        let (owner, name) = named.ok_or_else(|| missing("repoOwner and repoName"))?;
        Ok(Self {
            repository: format!("{owner}/{name}"),
            run: asked.run.ok_or_else(|| missing("checkRunId"))?,
            workflow_run: asked.workflow_run,
        })
    }
}

impl GitHub {
    pub async fn check(&self, place: &Place, asked: &Asked) -> Result<CheckDetails, Failure> {
        let Asked {
            repository,
            run,
            workflow_run,
        } = asked;
        let path = format!("repos/{repository}");
        let about = format!("{path}/check-runs/{run}");
        let check: CheckRun = self
            .program
            .read(&self.run(place, &["api", &about]).await?, "{}")?;
        let remarks = format!("{about}/annotations?per_page={MOST_ANNOTATIONS}");
        let remarks = self.run(place, &["api", &remarks]).await?;
        let Lenient(remarks): Lenient<Vec<Remark>> = self.program.read(&remarks, "[]")?;
        let mut is_cut = remarks.len() >= MOST_ANNOTATIONS;
        let own = || {
            let run = check.check_suite.as_ref()?.workflow_run.as_ref()?.id?;
            i64::try_from(run).ok()
        };
        let workflow_run = workflow_run.or_else(own);
        let mut failed_jobs = vec![];
        if let Some(run) = workflow_run {
            let jobs = format!("{path}/actions/runs/{run}/jobs?per_page={MOST_JOBS}");
            let jobs: Jobs = self
                .program
                .read(&self.run(place, &["api", &jobs]).await?, "{}")?;
            is_cut |= jobs.jobs.len() >= MOST_JOBS;
            let jobs = jobs.jobs.into_iter().map(JobRun::job).collect();
            let (jobs, are_cut) = Job::failed(jobs);
            is_cut |= are_cut;
            for job in jobs {
                let log = self.log(place, &path, &job).await;
                is_cut |= log.as_ref().is_some_and(|log| log.is_cut);
                failed_jobs.push((job, log));
            }
        }
        Ok(CheckDetails {
            run: check.id,
            workflow_run: workflow_run.and_then(|run| u64::try_from(run).ok()),
            name: check.name,
            status: check.status,
            conclusion: check.conclusion,
            url: check.html_url,
            details_url: check.details_url,
            output: check.output.map(|output| Output {
                title: output.title,
                summary: output.summary,
                text: output.text,
            }),
            annotations: remarks.into_iter().map(Remark::annotation).collect(),
            failed_jobs,
            is_cut,
        })
    }

    /// `None` if GitHub has no log, for example because it is too old.
    async fn log(&self, place: &Place, path: &str, job: &Job) -> Option<LogEnd> {
        if let Some(end) = self.logs.find(job) {
            return Some(end);
        }
        let logs = format!("{path}/actions/jobs/{}/logs", job.id);
        let log = self.run(place, &["api", &logs]).await.ok()?;
        let end = LogEnd::of(&log);
        self.logs.keep(job, end.clone());
        Some(end)
    }
}

#[derive(Deserialize)]
struct CheckRun {
    id: u64,
    #[serde(default, deserialize_with = "lenient")]
    name: String,
    status: Option<String>,
    conclusion: Option<String>,
    html_url: Option<String>,
    details_url: Option<String>,
    output: Option<Printed>,
    check_suite: Option<Suite>,
}

#[derive(Deserialize)]
struct Printed {
    title: Option<String>,
    summary: Option<String>,
    text: Option<String>,
}

#[derive(Deserialize)]
struct Suite {
    workflow_run: Option<WorkflowRun>,
}

#[derive(Deserialize)]
struct WorkflowRun {
    id: Option<u64>,
}

/// Nothing at all if one part of it is of a wrong kind.
#[derive(Deserialize)]
#[serde(bound = "T: DeserializeOwned + Default")]
struct Lenient<T>(#[serde(deserialize_with = "lenient")] T);

/// Takes no `null`. GitHub sends one for a title that is missing, and then Paseo shows none of the remarks.
fn not_null<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

#[derive(Deserialize)]
struct Remark {
    #[serde(default, deserialize_with = "not_null")]
    path: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    start_line: Option<u64>,
    #[serde(default, deserialize_with = "not_null")]
    end_line: Option<u64>,
    #[serde(default, deserialize_with = "not_null")]
    annotation_level: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    message: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    title: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    raw_details: Option<String>,
}

impl Remark {
    fn annotation(self) -> Annotation {
        let filled = |text: Option<String>| text.filter(|text| !text.is_empty());
        Annotation {
            path: filled(self.path),
            first_line: self.start_line,
            last_line: self.end_line,
            level: filled(self.annotation_level),
            message: filled(self.message),
            title: filled(self.title),
            more: filled(self.raw_details),
        }
    }
}

#[derive(Deserialize)]
struct Jobs {
    #[serde(default, deserialize_with = "lenient")]
    jobs: Vec<JobRun>,
}

#[derive(Deserialize)]
struct JobRun {
    id: u64,
    #[serde(default, deserialize_with = "lenient")]
    name: String,
    status: Option<String>,
    conclusion: Option<String>,
    html_url: Option<String>,
    completed_at: Option<String>,
}

impl JobRun {
    fn job(self) -> Job {
        Job {
            id: self.id,
            name: self.name,
            status: self.status,
            conclusion: self.conclusion,
            url: self.html_url,
            completed_at: self.completed_at.filter(|at| !at.is_empty()),
        }
    }
}
