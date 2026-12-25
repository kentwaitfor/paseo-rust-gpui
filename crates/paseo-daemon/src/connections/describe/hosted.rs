//! What a code host says about a workspace, in the form that clients read.

use paseo_core::pull_requests::{Access, CheckResult, Checks, Mergeable, PullRequest, Review};
use paseo_protocol::{
    CreationSnapshotWorkspaceGithubRuntime as Runtime,
    CreationSnapshotWorkspaceGithubRuntimeError as RuntimeError,
    CreationSnapshotWorkspaceGithubRuntimePullRequest as Request,
    CreationSnapshotWorkspaceGithubRuntimePullRequestChecksItem as Item,
    CreationSnapshotWorkspaceGithubRuntimePullRequestChecksItemStatus as Status,
    CreationSnapshotWorkspaceGithubRuntimePullRequestChecksStatus as Together,
    CreationSnapshotWorkspaceGithubRuntimePullRequestMergeable as Fits,
    CreationSnapshotWorkspaceGithubRuntimePullRequestReviewDecision as Decision,
};

use crate::code_hosts::Said;

pub fn runtime(said: Said) -> Runtime {
    Runtime {
        features_enabled: Some(said.access == Access::SignedIn),
        pull_request: Some(said.pull_request.map(request)),
        error: Some(said.error.map(|message| RuntimeError { message })),
        refreshed_at: None,
    }
}

fn request(found: PullRequest) -> Request {
    let together = found.checks_together();
    Request {
        number: found.number.map(super::number),
        url: found.url,
        title: found.title,
        state: found.state,
        base_ref_name: found.base,
        head_ref_name: found.head,
        is_merged: found.is_merged,
        is_draft: Some(found.is_draft),
        mergeable: Some(match found.mergeable {
            Mergeable::Yes => Fits::MERGEABLE,
            Mergeable::Conflicts => Fits::CONFLICTING,
            Mergeable::Unknown => Fits::UNKNOWN,
        }),
        checks_status: Some(match together {
            Checks::None => Together::None,
            Checks::Success => Together::Success,
            Checks::Failure => Together::Failure,
            Checks::Pending => Together::Pending,
        }),
        checks: Some(
            found
                .checks
                .into_iter()
                .map(|check| Item {
                    name: check.name,
                    status: match check.result {
                        CheckResult::Success => Status::Success,
                        CheckResult::Failure => Status::Failure,
                        CheckResult::Pending => Status::Pending,
                        CheckResult::Cancelled => Status::Cancelled,
                        CheckResult::Skipped => Status::Skipped,
                    },
                    url: check.url,
                    workflow: check.workflow,
                    duration: check.duration,
                    traits: super::traits(&check.traits),
                })
                .collect(),
        ),
        review_decision: Some(found.review.map(|review| match review {
            Review::Approved => Decision::Approved,
            Review::ChangesRequested => Decision::ChangesRequested,
            Review::Pending => Decision::Pending,
        })),
        repo_owner: found.repository.as_ref().map(|it| it.owner().to_owned()),
        repo_name: found.repository.map(|it| it.name().to_owned()),
        github: None,
    }
}
