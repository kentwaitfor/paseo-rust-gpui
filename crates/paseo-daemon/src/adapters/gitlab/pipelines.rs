//! Reads the checks of merge requests, which GitLab calls pipelines.

use paseo_core::pull_requests::{CheckDetails, Pipeline};

use super::reading::{FoundPipeline, Job, MergeRequest};
use super::{AskedCheck, Failure, GitLab, Place};

/// How many jobs GitLab returns at once.
const PAGE: usize = 100;
const MOST_PAGES: usize = 10;

impl GitLab {
    /// The newest one of a merge request. `None` also if it cannot be read, because the rest is still of use.
    pub(super) async fn pipeline_of(
        &self,
        place: &Place,
        found: &MergeRequest,
    ) -> Result<Option<Pipeline>, Failure> {
        let Some(id) = found.pipeline() else {
            return Ok(None);
        };
        match self.pipeline(place, &found.pipeline_project(), id).await {
            Err(failure) if failure.is_about_the_question() => {
                let why = failure.explanation();
                tracing::warn!(number = found.iid, why, "could not read a pipeline");
                Ok(None)
            }
            found => found.map(Some),
        }
    }

    async fn pipeline(
        &self,
        place: &Place,
        project: &str,
        id: impl std::fmt::Display,
    ) -> Result<Pipeline, Failure> {
        let path = format!("projects/{project}/pipelines/{id}");
        let args = ["api", &path];
        let (found, jobs) = futures_util::try_join!(
            self.ask::<FoundPipeline>(place, &args),
            self.jobs(place, &path)
        )?;
        Ok(found.with_jobs(jobs))
    }

    async fn jobs(&self, place: &Place, pipeline: &str) -> Result<Vec<Job>, Failure> {
        let mut all: Vec<Job> = vec![];
        for page in 1..=MOST_PAGES {
            let path = format!("{pipeline}/jobs?per_page={PAGE}&page={page}");
            let jobs: Vec<Job> = self.ask(place, &["api", &path]).await?;
            let is_last = jobs.len() < PAGE;
            for job in jobs {
                // A new job moves the others to the next page.
                match all.iter_mut().find(|known| known.id == job.id) {
                    Some(known) => *known = job,
                    None => all.push(job),
                }
            }
            if is_last {
                break;
            }
        }
        Ok(all)
    }

    pub(super) async fn check(
        &self,
        place: &Place,
        asked: &AskedCheck,
    ) -> Result<CheckDetails, Failure> {
        let asked_for = asked.pull_request.map(u64::try_from).and_then(Result::ok);
        let pipeline = match (asked_for, asked.run) {
            (Some(number), _) => {
                let found = self.merge_request(place, number).await?;
                let id = found.pipeline().ok_or_else(|| {
                    Failure::Useless(format!(
                        "No pipeline found for merge request !{}",
                        found.iid
                    ))
                })?;
                self.pipeline(place, &found.pipeline_project(), id).await?
            }
            (None, Some(run)) => self.pipeline(place, ":fullpath", run).await?,
            (None, None) => {
                let missing = "GitLab getCheckDetails requires a changeRequestNumber or checkRunId";
                return Err(Failure::Useless(missing.into()));
            }
        };
        Ok(CheckDetails {
            run: pipeline.id,
            workflow_run: None,
            name: pipeline.name(),
            status: None,
            conclusion: None,
            url: pipeline.url.clone(),
            details_url: pipeline.url.clone(),
            output: None,
            annotations: vec![],
            failed_jobs: vec![],
            is_cut: false,
            pipeline: Some(pipeline),
        })
    }
}
