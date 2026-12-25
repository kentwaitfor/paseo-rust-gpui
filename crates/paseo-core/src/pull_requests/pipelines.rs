//! GitLab's runs of all checks for one commit.

use super::{Check, CheckResult, Checks, Trait};

/// GitLab's words for a pipeline that is not done yet.
const RUNNING: [&str; 7] = [
    "created",
    "waiting_for_resource",
    "preparing",
    "pending",
    "running",
    "canceling",
    "scheduled",
];

/// Whether GitLab's word for the state of a pipeline says that it is not done yet.
pub fn is_running(state: &str) -> bool {
    RUNNING.contains(&state)
}

/// How a pipeline, one of its stages or a job stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Success,
    Failed,
    Running,
    Pending,
    Created,
    Canceled,
    Skipped,
    /// Somebody has to start it.
    Manual,
    Unknown,
}

impl Standing {
    /// What counts for a stage, the most important first.
    const BY_WEIGHT: [Self; 8] = [
        Self::Running,
        Self::Failed,
        Self::Pending,
        Self::Created,
        Self::Manual,
        Self::Canceled,
        Self::Skipped,
        Self::Success,
    ];

    fn read(state: &str) -> Self {
        match state {
            "success" | "passed" => Self::Success,
            "failed" => Self::Failed,
            "running" => Self::Running,
            "created" => Self::Created,
            "canceled" | "cancelled" => Self::Canceled,
            "skipped" => Self::Skipped,
            "manual" => Self::Manual,
            other if is_running(other) => Self::Pending,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    pub id: u64,
    /// GitLab's word for how it stands.
    pub state: String,
    pub url: Option<String>,
    /// The branch or tag that it is for.
    pub reference: Option<String>,
    pub commit: Option<String>,
    /// In the order in which they were made.
    jobs: Vec<PipelineJob>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PipelineJob {
    pub id: u64,
    pub name: String,
    pub stage: String,
    /// GitLab's word for how it stands.
    pub state: String,
    pub url: Option<String>,
    /// The others go on without it.
    pub may_fail: bool,
    pub seconds: Option<f64>,
}

pub struct Stage<'a> {
    pub name: &'a str,
    pub standing: Standing,
    pub jobs: Vec<&'a PipelineJob>,
}

impl Pipeline {
    pub fn with_jobs(mut self, mut jobs: Vec<PipelineJob>) -> Self {
        jobs.sort_by_key(|job| job.id);
        self.jobs = jobs;
        self
    }

    pub fn new(id: u64, state: String) -> Self {
        Self {
            id,
            state,
            url: None,
            reference: None,
            commit: None,
            jobs: vec![],
        }
    }

    pub fn name(&self) -> String {
        match self.reference.as_deref().filter(|name| !name.is_empty()) {
            Some(name) => format!("Pipeline ({name})"),
            None => format!("Pipeline #{}", self.id),
        }
    }

    pub fn standing(&self) -> Standing {
        Standing::read(&self.state)
    }

    pub fn stages(&self) -> Vec<Stage<'_>> {
        let mut stages: Vec<Stage> = vec![];
        for job in &self.jobs {
            match stages.iter_mut().find(|stage| stage.name == job.stage) {
                Some(stage) => stage.jobs.push(job),
                None => stages.push(Stage {
                    name: &job.stage,
                    standing: Standing::Unknown,
                    jobs: vec![job],
                }),
            }
        }
        for stage in &mut stages {
            let has = |standing: &Standing| stage.jobs.iter().any(|job| job.weight() == *standing);
            let first = Standing::BY_WEIGHT.into_iter().find(has);
            stage.standing = first.unwrap_or(Standing::Unknown);
        }
        stages
    }

    pub fn checks(&self) -> Vec<Check> {
        self.jobs.iter().map(PipelineJob::check).collect()
    }
}

impl PipelineJob {
    pub fn standing(&self) -> Standing {
        Standing::read(&self.state)
    }

    /// How it counts for its stage.
    fn weight(&self) -> Standing {
        match self.standing() {
            Standing::Failed | Standing::Manual if self.may_fail => Standing::Success,
            other => other,
        }
    }

    fn check(&self) -> Check {
        let standing = Standing::read(&self.state.to_lowercase());
        let (result, traits) = match (standing, self.may_fail) {
            (Standing::Success, _) => (CheckResult::Success, vec![]),
            // GitLab says that it passed with a warning.
            (Standing::Failed, true) => (CheckResult::Success, vec![Trait::Warning]),
            (Standing::Failed, false) => (CheckResult::Failure, vec![]),
            (Standing::Manual, true) => (CheckResult::Skipped, vec![Trait::Manual]),
            (Standing::Manual, false) => (
                CheckResult::Pending,
                vec![Trait::Manual, Trait::ActionRequired],
            ),
            (Standing::Canceled, _) => (CheckResult::Cancelled, vec![]),
            (Standing::Skipped, _) => (CheckResult::Skipped, vec![]),
            (Standing::Running | Standing::Pending | Standing::Created | Standing::Unknown, _) => {
                (CheckResult::Pending, vec![])
            }
        };
        Check {
            name: self.name.clone(),
            result,
            url: self.url.clone(),
            workflow: Some(self.stage.clone()),
            duration: None,
            run: Some(self.id),
            workflow_run: None,
            traits,
        }
    }
}

impl Checks {
    /// What GitLab says about a pipeline counts, whatever the jobs are. A job that somebody may start after a success
    /// would keep a merge request waiting forever.
    pub fn of_pipeline(state: &str) -> Self {
        match state {
            "success" | "passed" => Self::Success,
            "failed" => Self::Failure,
            "manual" => Self::Pending,
            other if is_running(other) => Self::Pending,
            _ => Self::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: u64, stage: &str, state: &str, may_fail: bool) -> PipelineJob {
        PipelineJob {
            id,
            name: format!("job {id}"),
            stage: stage.into(),
            state: state.into(),
            url: None,
            may_fail,
            seconds: None,
        }
    }

    #[test]
    fn a_stage_stands_as_its_most_important_job() {
        let jobs = vec![
            job(5, "deploy", "manual", true),
            job(4, "test", "failed", false),
            job(3, "test", "running", false),
            job(2, "build", "failed", true),
            job(1, "build", "success", false),
            job(6, "odd", "something", false),
        ];
        let pipeline = Pipeline::new(9, "running".into()).with_jobs(jobs);
        let stages = pipeline.stages();
        let stages: Vec<_> = stages
            .iter()
            .map(|stage| (stage.name, stage.standing, stage.jobs.len()))
            .collect();
        let expected = [
            ("build", Standing::Success, 2),
            ("test", Standing::Running, 2),
            ("deploy", Standing::Success, 1),
            ("odd", Standing::Unknown, 1),
        ];
        assert_eq!(stages, expected);
        assert_eq!(pipeline.name(), "Pipeline #9");
    }

    #[test]
    fn a_job_that_may_fail_does_not_hold_anything_up() {
        let check = |state: &str, may_fail| {
            let check = job(1, "test", state, may_fail).check();
            (check.result, check.traits)
        };
        use CheckResult::{Pending, Skipped, Success};
        assert_eq!(check("failed", true), (Success, vec![Trait::Warning]));
        assert_eq!(check("manual", true), (Skipped, vec![Trait::Manual]));
        let waits = vec![Trait::Manual, Trait::ActionRequired];
        assert_eq!(check("MANUAL", false), (Pending, waits));
        assert_eq!(check("something", false), (Pending, vec![]));
    }
}
