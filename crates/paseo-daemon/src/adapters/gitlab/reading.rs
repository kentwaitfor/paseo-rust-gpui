//! What the answers of `glab` mean.

use paseo_core::pull_requests::{
    Checks, Facts, GitLabFacts, Pipeline, PipelineFacts, PipelineJob, PullRequest,
};
use paseo_core::remotes::ProjectPath;
use serde::Deserialize;
use serde_json::Value;

use super::Failure;
use crate::adapters::host_program::not_null;

#[derive(Deserialize)]
pub struct MergeRequest {
    pub iid: u64,
    pub title: String,
    pub description: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub updated_at: String,
    pub web_url: String,
    state: String,
    pub source_branch: String,
    pub target_branch: String,
    #[serde(default, deserialize_with = "not_null")]
    pub sha: Option<String>,
    source_project_id: Option<u64>,
    target_project_id: Option<u64>,
    #[serde(default, deserialize_with = "not_null")]
    draft: Option<bool>,
    #[serde(default, deserialize_with = "not_null")]
    work_in_progress: Option<bool>,
    #[serde(default, deserialize_with = "not_null")]
    has_conflicts: Option<bool>,
    #[serde(default, deserialize_with = "not_null")]
    blocking_discussions_resolved: Option<bool>,
    #[serde(default, deserialize_with = "not_null")]
    merge_when_pipeline_succeeds: Option<bool>,
    approvals_required: Option<u64>,
    approvals_given: Option<u64>,
    merged_at: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    detailed_merge_status: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    merge_status: Option<String>,
    references: Option<References>,
    head_pipeline: Option<HeadPipeline>,
}

#[derive(Deserialize)]
pub struct References {
    #[serde(default, deserialize_with = "not_null")]
    full: Option<String>,
}

impl References {
    /// `full` is a text such as `group/below/app!7`.
    pub fn project(&self) -> Option<ProjectPath> {
        ProjectPath::read(self.full.as_deref()?.split(['!', '#']).next()?)
    }
}

#[derive(Deserialize)]
struct HeadPipeline {
    #[serde(default, deserialize_with = "not_null")]
    id: Option<u64>,
    project_id: Option<u64>,
    #[serde(default, deserialize_with = "not_null")]
    status: Option<String>,
    web_url: Option<String>,
}

impl MergeRequest {
    /// In Paseo's words.
    pub fn state(&self) -> &'static str {
        match self.state.as_str() {
            "opened" => "open",
            "merged" => "merged",
            _ => "closed",
        }
    }

    pub fn is_open(&self) -> bool {
        self.state() == "open"
    }

    /// The project that it is offered to.
    pub fn project(&self) -> Option<ProjectPath> {
        self.references.as_ref()?.project()
    }

    pub fn is_from_a_fork(&self) -> Result<bool, Failure> {
        let ids = self.source_project_id.zip(self.target_project_id);
        let ids = ids.ok_or_else(|| {
            Failure::Useless(format!(
                "Cannot tell whether merge request !{} comes from a fork: glab returned no source or target project id",
                self.iid
            ))
        });
        ids.map(|(source, target)| source != target)
    }

    pub fn pipeline(&self) -> Option<u64> {
        self.head_pipeline.as_ref()?.id
    }

    /// Who has the pipeline, as a part of an address. That of a fork can be in the fork.
    pub fn pipeline_project(&self) -> String {
        let of_pipeline = self.head_pipeline.as_ref();
        let id = of_pipeline.and_then(|pipeline| pipeline.project_id);
        match (id.or(self.target_project_id), self.project()) {
            (Some(id), _) => id.to_string(),
            (None, Some(project)) => project.encoded(),
            (None, None) => ":fullpath".into(),
        }
    }

    /// `pipeline` is what is known of its newest one.
    pub fn pull_request(
        self,
        approvals: Option<&Approvals>,
        pipeline: Option<&Pipeline>,
    ) -> PullRequest {
        let state = self.state();
        let is_merged = state == "merged" || self.merged_at.is_some();
        let repository = self.project();
        let head = self.head_pipeline.map(|pipeline| PipelineFacts {
            id: pipeline.id,
            state: pipeline.status,
            url: pipeline.web_url,
        });
        let head = head.unwrap_or_default();
        // The jobs and the state have to be of the same pipeline.
        let of_checks = pipeline.map(|pipeline| &*pipeline.state);
        let of_checks = of_checks.or(head.state.as_deref());
        let said_of_checks = of_checks.map_or(Checks::None, Checks::of_pipeline);
        let required = approvals.and_then(|approvals| approvals.approvals_required);
        let given = approvals.and_then(Approvals::given);
        let facts = GitLabFacts {
            detailed_merge_state: self.detailed_merge_status,
            merge_state: self.merge_status,
            has_conflicts: self.has_conflicts.unwrap_or(false),
            are_discussions_resolved: self.blocking_discussions_resolved.unwrap_or(true),
            approvals_required: required.or(self.approvals_required).unwrap_or(0),
            approvals_given: given.or(self.approvals_given).unwrap_or(0),
            pipeline: head,
            will_be_merged: self.merge_when_pipeline_succeeds.unwrap_or(false),
        };
        PullRequest {
            number: Some(self.iid),
            url: self.web_url,
            title: self.title,
            state: state.into(),
            is_merged,
            is_draft: self.draft.or(self.work_in_progress).unwrap_or(false),
            base: self.target_branch,
            head: self.source_branch,
            commit: self.sha,
            repository,
            mergeable: facts.mergeable(),
            checks: pipeline.map(Pipeline::checks).unwrap_or_default(),
            said_of_checks: Some(said_of_checks),
            review: None,
            facts: Some(Facts::GitLab(facts)),
        }
    }
}

#[derive(Deserialize)]
pub struct Approvals {
    approvals_required: Option<u64>,
    approvals_left: Option<u64>,
    approved_by: Option<Vec<Value>>,
}

impl Approvals {
    fn given(&self) -> Option<u64> {
        match &self.approved_by {
            Some(people) => Some(people.len() as u64),
            None => Some(
                self.approvals_required?
                    .saturating_sub(self.approvals_left?),
            ),
        }
    }
}

#[derive(Deserialize)]
pub struct Project {
    #[expect(dead_code, reason = "Paseo takes no answer without it")]
    path_with_namespace: String,
    pub default_branch: Option<String>,
    forked_from_project: Option<Origin>,
}

#[derive(Deserialize)]
struct Origin {
    #[serde(default, deserialize_with = "not_null")]
    path_with_namespace: Option<String>,
}

impl Project {
    pub fn parent(self) -> Option<ProjectPath> {
        ProjectPath::read(&self.forked_from_project?.path_with_namespace?)
    }
}

#[derive(Deserialize)]
pub struct FoundPipeline {
    id: u64,
    status: String,
    r#ref: Option<String>,
    sha: Option<String>,
    web_url: Option<String>,
}

impl FoundPipeline {
    pub fn with_jobs(self, jobs: Vec<Job>) -> Pipeline {
        let jobs = jobs.into_iter().map(|job| PipelineJob {
            id: job.id,
            name: job.name,
            stage: job.stage,
            state: job.status,
            url: job.web_url,
            may_fail: job.allow_failure.unwrap_or(false),
            seconds: job.duration,
        });
        let mut pipeline = Pipeline::new(self.id, self.status);
        pipeline.url = self.web_url;
        pipeline.reference = self.r#ref;
        pipeline.commit = self.sha;
        pipeline.with_jobs(jobs.collect())
    }
}

#[derive(Deserialize)]
pub struct Job {
    pub id: u64,
    name: String,
    stage: String,
    status: String,
    #[serde(default, deserialize_with = "not_null")]
    allow_failure: Option<bool>,
    web_url: Option<String>,
    duration: Option<f64>,
}
