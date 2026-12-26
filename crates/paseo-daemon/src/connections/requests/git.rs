//! What Git says about the folder of a workspace.

use std::sync::Arc;

use paseo_core::git::{Change, Commit, Distance, PUBLISH_REMOTE, Upstream};
use paseo_protocol::{
    CheckoutCommitsListRequest, CheckoutCommitsListResponse, CheckoutCommitsListResponsePayload,
    CheckoutCommitsListResponsePayloadCommitsItem,
    CheckoutCommitsListResponsePayloadCommitsItemFilesItem,
    CheckoutCommitsListResponsePayloadCommitsItemFilesItemStatus as FileStatus,
    CheckoutDiffGetResponsePayloadError, CheckoutDiffGetResponsePayloadErrorCode,
    CheckoutStatusRequest, CheckoutStatusResponse, CheckoutStatusResponsePayload,
    CheckoutStatusResponsePayloadOption, CheckoutStatusResponsePayloadOption2,
    CheckoutStatusResponsePayloadOption2AheadBehind, CheckoutStatusResponsePayloadOption3,
    CheckoutStatusResponsePayloadOptionBaseRefBranch,
    CheckoutStatusResponsePayloadOptionUpstreamState as UpstreamState, CheckoutWorktree,
    CheckoutWorktreesListRequest, CheckoutWorktreesListResponse,
    CheckoutWorktreesListResponsePayload, SessionInboundMessage as Request, SessionOutboundMessage,
};

mod actions;
mod branches;
mod committing;
mod diffs;
mod live;
mod merges;
mod pull_request_actions;
mod pull_request_details;
mod pull_requests;
mod searches;
mod worktrees;

pub use pull_requests::describe as describe_pull_request;
pub use worktrees::source as worktree;

use super::{Reply, unless_missing};
use crate::adapters::git::{self, Report};
use crate::code_hosts::Web;
use crate::connections::agent_requests::on_screen;
use crate::connections::describe::forge_web;
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, worktree_archives};
use crate::workspaces::Looker;

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    text: &str,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    let by = outbox.looker();
    let answer = match request {
        Request::CheckoutStatusRequest(request) => SessionOutboundMessage::CheckoutStatusResponse(
            Box::new(status(daemon, *request, by).await),
        ),
        Request::CheckoutPrStatusRequest(request) => {
            SessionOutboundMessage::CheckoutPrStatusResponse(Box::new(
                pull_requests::status(daemon, *request, by).await,
            ))
        }
        Request::CheckoutCommitsListRequest(request) => {
            SessionOutboundMessage::CheckoutCommitsListResponse(Box::new(
                commits(daemon, *request).await,
            ))
        }
        Request::CheckoutWorktreesListRequest(request) => {
            SessionOutboundMessage::CheckoutWorktreesListResponse(Box::new(
                worktrees(daemon, *request).await,
            ))
        }
        Request::PaseoWorktreeListRequest(request) => {
            SessionOutboundMessage::PaseoWorktreeListResponse(Box::new(
                worktrees::list(daemon, *request).await,
            ))
        }
        Request::PaseoWorktreeArchiveRequest(request) => {
            SessionOutboundMessage::PaseoWorktreeArchiveResponse(Box::new(
                worktree_archives::archive(daemon, *request, outbox).await,
            ))
        }
        Request::WorkspaceBaseBranchSetRequest(request) => {
            SessionOutboundMessage::WorkspaceBaseBranchSetResponse(Box::new(
                worktrees::set_base(daemon, *request).await,
            ))
        }
        Request::CreatePaseoWorktreeRequest(request) => {
            let made_from = request.cwd.clone();
            let made = worktrees::create(daemon, *request, on_screen(outbox)).await;
            let folder = made.as_ref().ok().and_then(|made| {
                let workspace = made.payload.workspace.as_ref()?;
                workspace.workspace_directory.as_deref()
            });
            if let Some(folder) = folder {
                daemon.workspaces.look(folder, by);
                daemon.workspaces.look(&made_from, by);
            }
            let made = made
                .map(|made| SessionOutboundMessage::CreatePaseoWorktreeResponse(Box::new(made)));
            return Ok(unless_missing(text, made));
        }
        Request::CheckoutCommitsFileDiffRequest(request) => {
            SessionOutboundMessage::CheckoutCommitsFileDiffResponse(Box::new(
                diffs::of_commit(daemon, *request).await,
            ))
        }
        Request::CheckoutDiffGetRequest(request) => {
            SessionOutboundMessage::CheckoutDiffGetResponse(Box::new(
                diffs::of_checkout(daemon, *request).await,
            ))
        }
        other => {
            let other = match branches::answer(daemon, other, by).await {
                Err(other) => other,
                answered => return answered,
            };
            let other = match merges::answer(daemon, other, by).await {
                Err(other) => other,
                answered => return answered,
            };
            let other = match committing::answer(daemon, other, outbox).await {
                Err(other) => other,
                answered => return answered,
            };
            let other = match pull_request_actions::answer(daemon, other, outbox).await {
                Err(other) => other,
                answered => return answered,
            };
            let other = match pull_request_details::answer(daemon, other).await {
                Err(other) => other,
                answered => return answered,
            };
            let other = match searches::answer(daemon, other).await {
                Err(other) => other,
                answered => return answered,
            };
            return live::answer(daemon, other, text, outbox).await;
        }
    };
    Ok(answer.into())
}

async fn status(
    daemon: &Daemon,
    request: CheckoutStatusRequest,
    by: Looker,
) -> CheckoutStatusResponse {
    let folder = daemon.workspaces.absolute(&request.cwd);
    daemon.workspaces.look(&folder, by);
    let shown = |report: Option<Report>, request| {
        let web = report
            .as_ref()
            .and_then(|report| daemon.code_hosts.shown(&folder, report).1);
        status_of(report, web, request)
    };
    let payload = match daemon.workspaces.repository(&folder).await {
        Ok(report) => shown(report, request),
        // What was known before still counts.
        Err(_) if let Some(before) = daemon.workspaces.state_of(&folder) => {
            shown(Some(before), request)
        }
        Err(error) => {
            let mut none = no_repository(request);
            none.error = Some(unknown(&error));
            CheckoutStatusResponsePayload::Option(Box::new(none))
        }
    };
    CheckoutStatusResponse {
        r#type: Default::default(),
        payload,
    }
}

/// `None` if there is no repository.
pub fn status_of(
    report: Option<Report>,
    web: Option<Web>,
    request: CheckoutStatusRequest,
) -> CheckoutStatusResponsePayload {
    let Some(report) = report else {
        let mut none = no_repository(request);
        none.upstream_ref = Some(None);
        none.worktree_relative_cwd = Some(None);
        return CheckoutStatusResponsePayload::Option(Box::new(none));
    };
    describe(report, web, request)
}

fn describe(
    report: Report,
    web: Option<Web>,
    request: CheckoutStatusRequest,
) -> CheckoutStatusResponsePayload {
    let is_ours = report.is_ours;
    let count = |count: u32| f64::from(count).into();
    let base = report.base;
    let (name, on, reference) = match base {
        Some(base) => (Some(base.name), base.branch, base.reference),
        None => (None, None, None),
    };
    let (state, followed) = match report.upstream {
        Upstream::Tracked {
            reference,
            distance,
        } => (UpstreamState::Tracked, Some((reference, distance))),
        Upstream::Gone => (UpstreamState::Gone, None),
        Upstream::None => (UpstreamState::None, None),
        Upstream::Unknown => (UpstreamState::Unknown, None),
    };
    let (upstream, distance): (_, Option<Distance>) = followed.unzip();
    let status = CheckoutStatusResponsePayloadOption2 {
        cwd: request.cwd,
        request_id: request.request_id,
        error: None,
        base_ref: name
            .as_deref()
            .map(|name| paseo_core::git::branch_name(name).to_owned()),
        base_ref_exact: Some(name),
        comparison_base_ref: Some(reference),
        default_base_ref: Some(report.main),
        base_ref_branch: Some(
            on.map(|on| CheckoutStatusResponsePayloadOptionBaseRefBranch {
                branch: on.branch,
                remote: on.remote,
                is_current: on.is_current,
            }),
        ),
        upstream_ref: Some(upstream),
        upstream_state: Some(state),
        ahead_of_origin: distance.map(|distance| count(distance.ahead)),
        behind_of_origin: distance.map(|distance| count(distance.behind)),
        ahead_behind: report
            .apart
            .map(|apart| CheckoutStatusResponsePayloadOption2AheadBehind {
                ahead: count(apart.ahead),
                behind: count(apart.behind),
            }),
        pull_remote: Some(report.pull_remote),
        // Older apps only offer the first push if it goes to `origin`.
        first_push_remote: Some(
            report
                .push_remote
                .clone()
                .filter(|remote| remote == PUBLISH_REMOTE),
        ),
        push_remote: Some(report.push_remote),
        worktree_relative_cwd: Some(report.below_root),
        forge_web: web.map(forge_web),
        is_git: Default::default(),
        is_paseo_owned_worktree: Default::default(),
        repo_root: report.root,
        main_repo_root: Some(report.main_root),
        current_branch: report.branch,
        is_dirty: report.dirty,
        has_remote: report.remote.is_some(),
        remote_url: report.remote,
    };
    match is_ours {
        true => CheckoutStatusResponsePayload::Option__(Box::new(of_our_worktree(status))),
        false => CheckoutStatusResponsePayload::Option_(Box::new(status)),
    }
}

/// The same for a worktree that Paseo made. There is always a base for it, and another first folder.
fn of_our_worktree(
    status: CheckoutStatusResponsePayloadOption2,
) -> CheckoutStatusResponsePayloadOption3 {
    let main_root = status.main_repo_root.flatten();
    CheckoutStatusResponsePayloadOption3 {
        cwd: status.cwd,
        error: status.error,
        request_id: status.request_id,
        base_ref_exact: status.base_ref_exact,
        comparison_base_ref: status.comparison_base_ref,
        default_base_ref: status.default_base_ref,
        base_ref_branch: status.base_ref_branch,
        upstream_ref: status.upstream_ref,
        upstream_state: status.upstream_state,
        pull_remote: status.pull_remote,
        push_remote: status.push_remote,
        first_push_remote: status.first_push_remote,
        worktree_relative_cwd: status.worktree_relative_cwd,
        forge_web: status.forge_web,
        is_git: Default::default(),
        is_paseo_owned_worktree: Default::default(),
        main_repo_root: main_root.unwrap_or_else(|| status.repo_root.clone()),
        repo_root: status.repo_root,
        current_branch: status.current_branch,
        is_dirty: status.is_dirty,
        base_ref: status.base_ref.unwrap_or_default(),
        ahead_behind: status.ahead_behind,
        ahead_of_origin: status.ahead_of_origin,
        behind_of_origin: status.behind_of_origin,
        has_remote: status.has_remote,
        remote_url: status.remote_url,
    }
}

fn unknown(error: &impl ToString) -> CheckoutDiffGetResponsePayloadError {
    CheckoutDiffGetResponsePayloadError {
        code: CheckoutDiffGetResponsePayloadErrorCode::UNKNOWN,
        message: error.to_string(),
    }
}

async fn commits(
    daemon: &Daemon,
    request: CheckoutCommitsListRequest,
) -> CheckoutCommitsListResponse {
    let found = git::commits(
        &daemon.workspaces.absolute(&request.cwd),
        daemon.workspaces.all_worktrees(),
    )
    .await;
    let error = found.as_ref().err().map(unknown);
    let found = found.unwrap_or_default();
    let is_new = |commit: &Commit| found.unpushed.contains(&commit.id);
    let own = found.own.iter().map(|commit| (commit, false));
    let of_base = found.of_base.iter().map(|commit| (commit, true));
    let commits = own.chain(of_base);
    let commits =
        commits.map(|(commit, on_base)| describe_commit(commit, !is_new(commit), on_base));
    CheckoutCommitsListResponse {
        r#type: Default::default(),
        payload: CheckoutCommitsListResponsePayload {
            cwd: request.cwd,
            commits: commits.collect(),
            base_ref: found.base,
            error,
            request_id: request.request_id,
        },
    }
}

fn describe_commit(
    commit: &Commit,
    is_on_remote: bool,
    is_on_base: bool,
) -> CheckoutCommitsListResponsePayloadCommitsItem {
    let files =
        commit.files.iter().map(
            |file| CheckoutCommitsListResponsePayloadCommitsItemFilesItem {
                path: file.path.clone(),
                additions: f64::from(file.added).into(),
                deletions: f64::from(file.deleted).into(),
                status: file.change.map(|change| match change {
                    Change::Added => FileStatus::Added,
                    Change::Modified => FileStatus::Modified,
                    Change::Deleted => FileStatus::Deleted,
                    Change::Renamed => FileStatus::Renamed,
                }),
            },
        );
    CheckoutCommitsListResponsePayloadCommitsItem {
        sha: commit.id.clone(),
        short_sha: commit.short_id.clone(),
        subject: commit.subject.clone(),
        author_name: commit.author.clone(),
        author_date: commit.date.clone(),
        is_on_remote,
        is_on_base: Some(is_on_base),
        files: files.collect(),
    }
}

async fn worktrees(
    daemon: &Daemon,
    request: CheckoutWorktreesListRequest,
) -> CheckoutWorktreesListResponse {
    let folder = daemon.workspaces.absolute(&request.cwd);
    // A folder that Paseo made is not part of a repository around it.
    let found = match daemon.workspaces.is_apart(&folder) {
        true => Ok(vec![]),
        false => git::worktrees(&folder).await,
    };
    let error = found.as_ref().err().map(unknown);
    let worktrees = found.unwrap_or_default().into_iter();
    let worktrees = worktrees.map(|place| CheckoutWorktree {
        path: place.worktree.path,
        branch_name: place.worktree.branch,
        head: place.worktree.head,
        created_at: place.created_at,
        contains_cwd: place.is_here,
    });
    CheckoutWorktreesListResponse {
        r#type: Default::default(),
        payload: CheckoutWorktreesListResponsePayload {
            cwd: request.cwd,
            worktrees: worktrees.collect(),
            error,
            request_id: request.request_id,
        },
    }
}

fn no_repository(request: CheckoutStatusRequest) -> CheckoutStatusResponsePayloadOption {
    CheckoutStatusResponsePayloadOption {
        cwd: request.cwd,
        request_id: request.request_id,
        error: None,
        base_ref_exact: None,
        comparison_base_ref: None,
        default_base_ref: None,
        base_ref_branch: None,
        upstream_ref: None,
        upstream_state: None,
        pull_remote: None,
        push_remote: None,
        first_push_remote: None,
        worktree_relative_cwd: None,
        forge_web: None,
        is_git: Default::default(),
        is_paseo_owned_worktree: Default::default(),
        repo_root: (),
        current_branch: (),
        is_dirty: (),
        base_ref: (),
        ahead_behind: (),
        ahead_of_origin: (),
        behind_of_origin: (),
        has_remote: false,
        remote_url: (),
    }
}
