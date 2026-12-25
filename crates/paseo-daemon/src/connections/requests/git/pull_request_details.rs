//! Requests about what people wrote about a pull request, and about its checks.

use paseo_core::pull_requests::{
    Access, Annotation, CheckDetails, Entry, Job, Kind, LogEnd, NoTimeline, NoTimelineReason,
    Remark, Timeline, Verdict,
};
use paseo_core::remotes::Repository;
use paseo_protocol::{
    CheckoutCheckDetails, CheckoutCheckDetailsAnnotationsItem, CheckoutCheckDetailsFailedJobsItem,
    CheckoutCheckDetailsOutput, CheckoutDiffGetResponsePayloadError as WireError,
    CheckoutForgeGetCheckDetailsRequest, CheckoutForgeGetCheckDetailsResponse,
    CheckoutForgeGetCheckDetailsResponsePayload, CheckoutGithubGetCheckDetailsRequest,
    CheckoutGithubGetCheckDetailsResponse, CheckoutGithubGetCheckDetailsResponsePayload,
    PullRequestTimelineRequest, PullRequestTimelineResponse, PullRequestTimelineResponsePayload,
    PullRequestTimelineResponsePayloadError as TimelineError,
    PullRequestTimelineResponsePayloadErrorForbidden as ForbiddenError,
    PullRequestTimelineResponsePayloadErrorNotFound as NotFoundError,
    PullRequestTimelineResponsePayloadErrorUnknown as UnknownError,
    PullRequestTimelineResponsePayloadItemsItem as Item,
    PullRequestTimelineResponsePayloadItemsItemComment as CommentItem,
    PullRequestTimelineResponsePayloadItemsItemCommentLocation as Location,
    PullRequestTimelineResponsePayloadItemsItemReview as ReviewItem,
    PullRequestTimelineResponsePayloadItemsItemReviewReviewState as ReviewState,
    SessionInboundMessage as Request, SessionOutboundMessage as Answer,
};
use serde_json::json;

use super::{Reply, unknown};
use crate::code_hosts::{AskedCheck, There};
use crate::connections::Daemon;
use crate::connections::describe::number;

/// Gives the request back if it is about something else.
pub async fn answer(daemon: &Daemon, request: Request) -> Result<Reply, Request> {
    let answer = match request {
        Request::PullRequestTimelineRequest(request) => {
            Answer::PullRequestTimelineResponse(Box::new(timeline(daemon, *request).await))
        }
        Request::CheckoutForgeGetCheckDetailsRequest(request) => {
            Answer::CheckoutForgeGetCheckDetailsResponse(Box::new(check(daemon, *request).await))
        }
        // What older apps say.
        Request::CheckoutGithubGetCheckDetailsRequest(request) => {
            let answer = check(daemon, renamed(*request)).await.payload;
            Answer::CheckoutGithubGetCheckDetailsResponse(Box::new(
                CheckoutGithubGetCheckDetailsResponse {
                    r#type: Default::default(),
                    payload: CheckoutGithubGetCheckDetailsResponsePayload {
                        cwd: answer.cwd,
                        success: answer.success,
                        details: answer.details,
                        error: answer.error,
                        request_id: answer.request_id,
                    },
                },
            ))
        }
        other => return Err(other),
    };
    Ok(answer.into())
}

/// The code host of a folder.
async fn there(daemon: &Daemon, cwd: &str) -> Result<There, WireError> {
    let folder = daemon.workspaces.absolute(cwd);
    let report = daemon.workspaces.repository(&folder).await;
    let report = report.map_err(|error| unknown(&error))?;
    let there = daemon.code_hosts.find(&folder, report.as_ref(), cwd).await;
    there.map_err(|error| unknown(&error))
}

async fn timeline(
    daemon: &Daemon,
    request: PullRequestTimelineRequest,
) -> PullRequestTimelineResponse {
    let (found, access) = find_timeline(daemon, &request).await;
    let (items, is_cut, error, asked) = match found {
        Ok(found) => {
            let items = found.entries.into_iter().map(describe_entry).collect();
            (items, found.is_cut, None, number(found.number))
        }
        Err(why) => (vec![], false, Some(describe_error(why)), request.pr_number),
    };
    PullRequestTimelineResponse {
        r#type: Default::default(),
        payload: Some(PullRequestTimelineResponsePayload {
            cwd: Some(request.cwd),
            pr_number: Some(Some(asked)),
            items: Some(items),
            truncated: Some(is_cut),
            error: Some(error),
            request_id: Some(request.request_id),
            github_features_enabled: Some(access.is_none()),
            auth_state: access.map(|access| {
                json!(match access {
                    Access::NoProgram => "cli_missing",
                    Access::NoRemote => "no_remote",
                    _ => "unauthenticated",
                })
            }),
        }),
    }
}

/// Also returns why the user cannot ask at all, if so.
async fn find_timeline(
    daemon: &Daemon,
    request: &PullRequestTimelineRequest,
) -> (Result<Timeline, NoTimeline>, Option<Access>) {
    let failed = |message: &str| {
        Err(NoTimeline {
            reason: NoTimelineReason::Unknown,
            message: message.into(),
        })
    };
    let Some((repository, number)) = named(request) else {
        let invalid = "Pull request timeline request has invalid PR identity";
        return (failed(invalid), None);
    };
    let Ok(there) = there(daemon, &request.cwd).await else {
        let nowhere = "No supported forge remote is configured for this workspace";
        return (failed(nowhere), Some(Access::NoRemote));
    };
    let hosts = &daemon.code_hosts;
    if let Err(access) = hosts.sign_in(&there).await {
        let signed_out = "GitHub CLI is unavailable or not authenticated";
        return (failed(signed_out), Some(access));
    }
    (hosts.timeline(&there, &repository, number).await, None)
}

/// The pull request that is meant. `None` if there can be none like this.
fn named(request: &PullRequestTimelineRequest) -> Option<(Repository, u64)> {
    let is_name = |name: &str| {
        let is_fine = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
        !name.is_empty() && name.bytes().all(is_fine)
    };
    let asked = request.pr_number.0;
    let is_whole = asked.fract() == 0.0 && asked > 0.0;
    let repository = Repository {
        owner: request.repo_owner.clone(),
        name: request.repo_name.clone(),
    };
    let is_fine = is_whole && is_name(&repository.owner) && is_name(&repository.name);
    is_fine.then_some((repository, asked as u64))
}

fn describe_error(why: NoTimeline) -> TimelineError {
    let message = Some(why.message);
    match why.reason {
        NoTimelineReason::NotFound => TimelineError::NotFound(Box::new(NotFoundError {
            kind: Default::default(),
            message,
        })),
        NoTimelineReason::Forbidden => TimelineError::Forbidden(Box::new(ForbiddenError {
            kind: Default::default(),
            message,
        })),
        NoTimelineReason::Unknown => TimelineError::Unknown(Box::new(UnknownError {
            kind: Default::default(),
            message,
        })),
    }
}

fn describe_entry(entry: Entry) -> Item {
    let (login, url, picture) = match entry.author {
        Some(author) => (author.login, author.url, author.picture),
        None => (None, None, None),
    };
    let author = Some(login.unwrap_or_else(|| "unknown".into()));
    let at = Some((entry.at as f64).into());
    match entry.kind {
        Kind::Review(verdict) => Item::Review(Box::new(ReviewItem {
            id: Some(entry.id),
            kind: Default::default(),
            author,
            author_url: Some(url),
            avatar_url: Some(picture),
            body: Some(entry.body),
            created_at: at,
            url: Some(entry.url),
            review_state: Some(match verdict {
                Verdict::Approved => ReviewState::Approved,
                Verdict::ChangesRequested => ReviewState::ChangesRequested,
                Verdict::Commented => ReviewState::Commented,
            }),
        })),
        Kind::Comment(remark) => Item::Comment(Box::new(CommentItem {
            id: Some(entry.id),
            kind: Default::default(),
            author,
            author_url: Some(url),
            avatar_url: Some(picture),
            body: Some(entry.body),
            created_at: at,
            url: Some(entry.url),
            review_id: remark.as_ref().and_then(|remark| remark.review.clone()),
            thread_id: None,
            thread_is_resolved: None,
            location: remark.map(describe_location),
        })),
    }
}

fn describe_location(remark: Remark) -> Location {
    Location {
        path: remark.path,
        line: remark.line.map(number),
        start_line: remark.first_line.map(number),
        thread_id: remark.thread,
        is_resolved: Some(remark.is_resolved),
        is_outdated: Some(remark.is_outdated),
    }
}

async fn check(
    daemon: &Daemon,
    request: CheckoutForgeGetCheckDetailsRequest,
) -> CheckoutForgeGetCheckDetailsResponse {
    let (details, error) = match find_check(daemon, &request).await {
        Ok(found) => (Some(describe_check(found)), None),
        Err(error) => (None, Some(error)),
    };
    CheckoutForgeGetCheckDetailsResponse {
        r#type: Default::default(),
        payload: CheckoutForgeGetCheckDetailsResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            details: Some(details),
            error,
            request_id: request.request_id,
        },
    }
}

async fn find_check(
    daemon: &Daemon,
    request: &CheckoutForgeGetCheckDetailsRequest,
) -> Result<CheckDetails, WireError> {
    if request.check_run_id.is_none() && request.workflow_run_id.is_none() {
        let nothing = "Check details request must address a check by checkRunId or workflowRunId";
        return Err(unknown(&nothing));
    }
    let there = there(daemon, &request.cwd).await?;
    let filled = |name: &Option<String>| name.clone().filter(|name| !name.is_empty());
    let named = filled(&request.repo_owner).zip(filled(&request.repo_name));
    let (owner, name) =
        named.ok_or_else(|| unknown(&"GitHub getCheckDetails requires repoOwner and repoName"))?;
    let run = request.check_run_id;
    let asked = AskedCheck {
        folder: daemon.workspaces.absolute(&request.cwd),
        repository: format!("{owner}/{name}"),
        run: run.ok_or_else(|| unknown(&"GitHub getCheckDetails requires checkRunId"))?,
        workflow_run: request.workflow_run_id,
    };
    let found = daemon.code_hosts.check(&there, asked).await;
    found.map_err(|error| unknown(&error))
}

fn describe_check(details: CheckDetails) -> CheckoutCheckDetails {
    CheckoutCheckDetails {
        check_run_id: number(details.run),
        workflow_run_id: Some(details.workflow_run.map(number)),
        name: details.name,
        status: Some(details.status),
        conclusion: Some(details.conclusion),
        url: Some(details.url),
        details_url: Some(details.details_url),
        output: Some(details.output.map(|output| CheckoutCheckDetailsOutput {
            title: Some(output.title),
            summary: Some(output.summary),
            text: Some(output.text),
        })),
        annotations: Some(
            details
                .annotations
                .into_iter()
                .map(describe_annotation)
                .collect(),
        ),
        failed_jobs: Some(details.failed_jobs.into_iter().map(describe_job).collect()),
        truncated: Some(details.is_cut),
        pipeline: None,
    }
}

fn describe_annotation(one: Annotation) -> CheckoutCheckDetailsAnnotationsItem {
    CheckoutCheckDetailsAnnotationsItem {
        path: one.path,
        start_line: one.first_line.map(number),
        end_line: one.last_line.map(number),
        annotation_level: one.level,
        message: one.message,
        title: one.title,
        raw_details: one.more,
    }
}

fn describe_job((job, log): (Job, Option<LogEnd>)) -> CheckoutCheckDetailsFailedJobsItem {
    let (text, is_cut) = log.map(|log| (log.text, log.is_cut)).unzip();
    CheckoutCheckDetailsFailedJobsItem {
        job_id: number(job.id),
        name: job.name,
        status: Some(job.status),
        conclusion: Some(job.conclusion),
        url: Some(job.url),
        log_tail: text,
        log_truncated: is_cut,
    }
}

fn renamed(request: CheckoutGithubGetCheckDetailsRequest) -> CheckoutForgeGetCheckDetailsRequest {
    CheckoutForgeGetCheckDetailsRequest {
        r#type: Default::default(),
        cwd: request.cwd,
        repo_owner: request.repo_owner,
        repo_name: request.repo_name,
        check_run_id: request.check_run_id,
        workflow_run_id: request.workflow_run_id,
        change_request_number: request.change_request_number,
        request_id: request.request_id,
    }
}
