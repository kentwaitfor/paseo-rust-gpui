//! Pull requests, as clients see them.

use std::sync::Arc;

use paseo_core::pull_requests::{
    Access, Check, CheckResult, Checks, Facts, GitHubFacts, GitLabFacts, Mergeable, PullRequest,
    Review,
};
use paseo_protocol::{
    CheckoutPrStatus, CheckoutPrStatusChecksItem, CheckoutPrStatusGithub,
    CheckoutPrStatusGithubAutoMergeRequest, CheckoutPrStatusGithubRepository,
    CheckoutPrStatusMergeable, CheckoutPrStatusRequest, CheckoutPrStatusResponse,
    CheckoutPrStatusResponsePayload as Payload,
};
use serde_json::{Map, Value, json};

use super::unknown;
use crate::code_hosts::Said;
use crate::connections::Daemon;
use crate::connections::describe::{number, traits};
use crate::workspaces::Looker;

pub async fn status(
    daemon: &Daemon,
    request: CheckoutPrStatusRequest,
    by: Looker,
) -> CheckoutPrStatusResponse {
    let folder = daemon.workspaces.absolute(&request.cwd);
    daemon.workspaces.look(&folder, by);
    let said = match daemon.workspaces.repository(&folder).await {
        Ok(Some(report)) => Ok(daemon.code_hosts.ask(&folder, &report).await),
        Ok(None) => Ok(Said::none()),
        Err(error) => Err(error),
    };
    let payload = match said {
        Ok(said) => describe(request.cwd, request.request_id, said),
        Err(error) => Payload {
            // Older apps read a host that is missing as GitHub.
            forge: Some("github".into()),
            error: Some(unknown(&error)),
            ..describe(request.cwd, request.request_id, Said::none())
        },
    };
    CheckoutPrStatusResponse {
        r#type: Default::default(),
        payload,
    }
}

/// Asks the code host again after something was done that it can know of. The answer about what was done comes after it, so
/// that whoever then asks about the pull request hears of the change.
pub async fn ask_again(daemon: &Arc<Daemon>, folder: &str) {
    let folder = daemon.workspaces.absolute(folder);
    daemon.code_hosts.forget(&folder);
    let daemon = Arc::clone(daemon);
    // Others need the answer too, if this client leaves.
    let work = tokio::spawn(async move {
        if let Ok(Some(report)) = daemon.workspaces.repository(&folder).await {
            daemon.code_hosts.ask_again(&folder, &report).await;
        }
    });
    if let Err(error) = work.await {
        tracing::error!(%error, "a code host was not asked again");
    }
}

pub fn describe(cwd: String, request_id: String, said: Said) -> Payload {
    let Said {
        host,
        access,
        pull_request,
        error,
    } = said;
    Payload {
        cwd,
        status: pull_request.map(|found| describe_one(found, host.clone())),
        github_features_enabled: access == Access::SignedIn,
        auth_state: Some(json!(match access {
            Access::SignedIn => "authenticated",
            Access::SignedOut => "unauthenticated",
            Access::NoProgram => "cli_missing",
            Access::NoRemote => "no_remote",
            Access::Failed => "error",
        })),
        forge: host,
        error: error.as_ref().map(unknown),
        request_id,
    }
}

fn describe_one(found: PullRequest, host: Option<String>) -> CheckoutPrStatus {
    let review = found.review.map(|review| match review {
        Review::Approved => "approved",
        Review::ChangesRequested => "changes_requested",
        Review::Pending => "pending",
    });
    let checks_status = match found.checks_together() {
        Checks::None => "none",
        Checks::Success => "success",
        Checks::Failure => "failure",
        Checks::Pending => "pending",
    };
    let (github, facts) = match found.facts {
        Some(Facts::GitHub(facts)) => {
            let github = describe_github(facts);
            let mut facts = Map::from_iter([("forge".to_owned(), json!("github"))]);
            if let Ok(Value::Object(more)) = serde_json::to_value(&github) {
                facts.extend(more);
            }
            (Some(github), Some(Value::Object(facts)))
        }
        Some(Facts::GitLab(facts)) => (None, Some(describe_gitlab(facts))),
        Some(Facts::Gitea(facts)) => (
            None,
            Some(json!({
                "forge": "gitea",
                "mergeable": facts.can_be_merged,
                "hasMerged": facts.is_merged,
                "ciStatus": null,
            })),
        ),
        None => (None, None),
    };
    CheckoutPrStatus {
        forge: host,
        project_path: found.repository.as_ref().map(ToString::to_string),
        number: found.number.map(number),
        url: found.url,
        title: found.title,
        state: found.state,
        base_ref_name: found.base,
        head_ref_name: found.head,
        is_merged: found.is_merged,
        is_draft: Some(found.is_draft),
        mergeable: Some(match found.mergeable {
            Mergeable::Yes => CheckoutPrStatusMergeable::MERGEABLE,
            Mergeable::Conflicts => CheckoutPrStatusMergeable::CONFLICTING,
            Mergeable::Unknown => CheckoutPrStatusMergeable::UNKNOWN,
        }),
        checks: Some(found.checks.into_iter().map(describe_check).collect()),
        checks_status: Some(checks_status.into()),
        review_decision: Some(review.map(str::to_owned)),
        repo_owner: found.repository.as_ref().map(|it| it.owner().to_owned()),
        repo_name: found.repository.map(|it| it.name().to_owned()),
        github,
        forge_specific: facts,
    }
}

fn describe_check(check: Check) -> CheckoutPrStatusChecksItem {
    let status = match check.result {
        CheckResult::Success => "success",
        CheckResult::Failure => "failure",
        CheckResult::Pending => "pending",
        CheckResult::Cancelled => "cancelled",
        CheckResult::Skipped => "skipped",
    };
    CheckoutPrStatusChecksItem {
        name: check.name,
        status: status.into(),
        url: check.url,
        workflow: check.workflow,
        duration: check.duration,
        check_run_id: check.run.map(number),
        workflow_run_id: check.workflow_run.map(number),
        traits: traits(&check.traits),
    }
}

fn describe_gitlab(facts: GitLabFacts) -> Value {
    json!({
        "forge": "gitlab",
        "detailedMergeStatus": facts.detailed_merge_state,
        "mergeStatus": facts.merge_state,
        "hasConflicts": facts.has_conflicts,
        "blockingDiscussionsResolved": facts.are_discussions_resolved,
        "approvalsRequired": facts.approvals_required,
        "approvalsGiven": facts.approvals_given,
        "pipelineStatus": facts.pipeline.state,
        "pipelineId": facts.pipeline.id,
        "pipelineUrl": facts.pipeline.url,
        "mergeWhenPipelineSucceeds": facts.will_be_merged,
    })
}

fn describe_github(facts: GitHubFacts) -> CheckoutPrStatusGithub {
    let auto_merge = facts.auto_merge;
    let auto_merge = auto_merge.map(|auto| CheckoutPrStatusGithubAutoMergeRequest {
        enabled_at: Some(auto.enabled_at),
        merge_method: Some(auto.method),
        enabled_by: Some(auto.enabled_by),
    });
    let rules = facts.rules;
    CheckoutPrStatusGithub {
        merge_state_status: Some(facts.merge_state),
        auto_merge_request: Some(auto_merge),
        viewer_can_enable_auto_merge: Some(facts.can_enable_auto_merge),
        viewer_can_disable_auto_merge: Some(facts.can_disable_auto_merge),
        viewer_can_merge_as_admin: Some(facts.can_merge_as_admin),
        viewer_can_update_branch: Some(facts.can_update_branch),
        repository: Some(CheckoutPrStatusGithubRepository {
            auto_merge_allowed: Some(rules.auto_merge),
            merge_commit_allowed: Some(rules.merge_commit),
            squash_merge_allowed: Some(rules.squash),
            rebase_merge_allowed: Some(rules.rebase),
            viewer_default_merge_method: Some(rules.usual_method),
        }),
        is_merge_queue_enabled: Some(facts.has_merge_queue),
        is_in_merge_queue: Some(facts.is_in_merge_queue),
    }
}
