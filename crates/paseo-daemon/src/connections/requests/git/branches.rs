//! Requests about branches and stashes.

use std::path::Path;
use std::sync::Arc;

use paseo_core::git::{Maker, NewName, Search, Stash};
use paseo_protocol::{
    BranchSuggestionsRequest, BranchSuggestionsResponse, BranchSuggestionsResponsePayload,
    BranchSuggestionsResponsePayloadBranchDetailsItem as Detail, CheckoutRefreshRequest,
    CheckoutRefreshResponse, CheckoutRefreshResponsePayload, CheckoutRenameBranchRequest,
    CheckoutRenameBranchResponse, CheckoutRenameBranchResponsePayload, CheckoutSwitchBranchRequest,
    CheckoutSwitchBranchResponse, CheckoutSwitchBranchResponsePayload,
    CheckoutSwitchBranchResponsePayloadSource as WireSource, SessionInboundMessage as Request,
    SessionOutboundMessage as Answer, StashListRequest, StashListResponse,
    StashListResponsePayload, StashListResponsePayloadEntriesItem, StashPopRequest,
    StashPopResponse, StashPopResponsePayload, StashSaveRequest, StashSaveResponse,
    StashSaveResponsePayload, ValidateBranchRequest, ValidateBranchResponse,
    ValidateBranchResponsePayload,
};

use super::actions::{act, describe};
use super::{Reply, unknown};
use crate::adapters::git::{self, Failure, Found, Source};
use crate::connections::Daemon;
use crate::workspaces::Looker;

/// Gives the request back if it is about something else.
pub async fn answer(daemon: &Arc<Daemon>, request: Request, by: Looker) -> Result<Reply, Request> {
    let answer = match request {
        Request::ValidateBranchRequest(request) => {
            Answer::ValidateBranchResponse(Box::new(find(daemon, *request).await))
        }
        Request::BranchSuggestionsRequest(request) => {
            Answer::BranchSuggestionsResponse(Box::new(suggest(daemon, *request).await))
        }
        Request::CheckoutSwitchBranchRequest(request) => {
            Answer::CheckoutSwitchBranchResponse(Box::new(switch(daemon, *request, by).await))
        }
        Request::CheckoutRenameBranchRequest(request) => {
            Answer::CheckoutRenameBranchResponse(Box::new(rename(daemon, *request, by).await))
        }
        Request::StashSaveRequest(request) => {
            Answer::StashSaveResponse(Box::new(save(daemon, *request, by).await))
        }
        Request::StashPopRequest(request) => {
            Answer::StashPopResponse(Box::new(take_back(daemon, *request, by).await))
        }
        Request::StashListRequest(request) => {
            Answer::StashListResponse(Box::new(stashes(*request).await))
        }
        Request::CheckoutRefreshRequest(request) => {
            Answer::CheckoutRefreshResponse(Box::new(refresh(daemon, *request, by).await))
        }
        other => return Err(other),
    };
    Ok(answer.into())
}

async fn find(daemon: &Daemon, request: ValidateBranchRequest) -> ValidateBranchResponse {
    let folder = daemon.workspaces.absolute(&request.cwd);
    let found = git::find(&folder, &request.branch_name).await;
    let error = found.as_ref().err().map(ToString::to_string);
    let found = found.ok().flatten();
    ValidateBranchResponse {
        r#type: Default::default(),
        payload: ValidateBranchResponsePayload {
            exists: found.is_some(),
            is_remote: matches!(found, Some(Found::OnOrigin(_))),
            resolved_ref: found.map(|found| match found {
                Found::Here(name) => name,
                Found::OnOrigin(name) => format!("origin/{name}"),
            }),
            error,
            request_id: request.request_id,
        },
    }
}

async fn suggest(daemon: &Daemon, request: BranchSuggestionsRequest) -> BranchSuggestionsResponse {
    let folder = daemon.workspaces.absolute(&request.cwd);
    let search = Search {
        text: request.query.as_deref().unwrap_or_default(),
        limit: request.limit,
    };
    let found = git::suggest(&folder, search, request.ref_mode.is_some()).await;
    let error = found.as_ref().err().map(ToString::to_string);
    let details = found.unwrap_or_default().into_iter();
    let details = details.map(|(branch, apart)| Detail {
        name: branch.name,
        committer_date: (branch.time as f64).into(),
        has_local: Some(branch.local.is_some()),
        has_remote: Some(branch.remote.is_some()),
        local_ahead: apart.map(|(ahead, _)| ahead),
        local_behind: apart.map(|(_, behind)| behind),
    });
    let details: Vec<Detail> = details.collect();
    BranchSuggestionsResponse {
        r#type: Default::default(),
        payload: BranchSuggestionsResponsePayload {
            branches: details.iter().map(|branch| branch.name.clone()).collect(),
            branch_details: Some(details),
            error,
            request_id: request.request_id,
        },
    }
}

async fn switch(
    daemon: &Arc<Daemon>,
    request: CheckoutSwitchBranchRequest,
    by: Looker,
) -> CheckoutSwitchBranchResponse {
    let (folder, branch) = (request.cwd.clone(), request.branch.clone());
    let all = daemon.workspaces.all_worktrees().to_owned();
    let switch = async move { git::switch(&folder, &branch, &all).await };
    let done = act(daemon, &request.cwd, by, switch).await;
    CheckoutSwitchBranchResponse {
        r#type: Default::default(),
        payload: CheckoutSwitchBranchResponsePayload {
            cwd: request.cwd,
            success: done.is_ok(),
            branch: request.branch,
            source: done.as_ref().ok().map(|source| match source {
                Source::Local => WireSource::Local,
                Source::Remote => WireSource::Remote,
            }),
            error: done.err(),
            request_id: request.request_id,
        },
    }
}

async fn rename(
    daemon: &Arc<Daemon>,
    request: CheckoutRenameBranchRequest,
    by: Looker,
) -> CheckoutRenameBranchResponse {
    let done = match NewName::new(&request.branch) {
        Ok(name) => {
            let folder = request.cwd.clone();
            let rename = async move { git::rename(&folder, &name).await };
            act(daemon, &request.cwd, by, rename).await
        }
        Err(reason) => Err(unknown(&reason)),
    };
    CheckoutRenameBranchResponse {
        r#type: Default::default(),
        payload: CheckoutRenameBranchResponsePayload {
            request_id: request.request_id,
            success: done.is_ok(),
            cwd: request.cwd,
            current_branch: done.as_ref().ok().cloned().flatten(),
            error: done.err(),
        },
    }
}

async fn save(daemon: &Arc<Daemon>, request: StashSaveRequest, by: Looker) -> StashSaveResponse {
    let folder = request.cwd.clone();
    let message = Stash::message(request.branch.as_deref());
    let save = async move { git::save(&folder, &message).await };
    let error = act(daemon, &request.cwd, by, save).await.err();
    StashSaveResponse {
        r#type: Default::default(),
        payload: StashSaveResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}

async fn take_back(daemon: &Arc<Daemon>, request: StashPopRequest, by: Looker) -> StashPopResponse {
    let (folder, index) = (request.cwd.clone(), request.stash_index);
    let take_back = async move { git::take_back(&folder, index).await };
    let error = act(daemon, &request.cwd, by, take_back).await.err();
    StashPopResponse {
        r#type: Default::default(),
        payload: StashPopResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}

async fn stashes(request: StashListRequest) -> StashListResponse {
    let found = git::stashes(&request.cwd).await;
    let error = found.as_ref().err().map(describe);
    let also_others = request.paseo_only == Some(false);
    let entries = found.unwrap_or_default().into_iter().filter_map(|stash| {
        let (is_paseo, branch) = match stash.made_by {
            Maker::Paseo { branch } => (true, branch),
            Maker::Other => (false, None),
        };
        (is_paseo || also_others).then_some(StashListResponsePayloadEntriesItem {
            index: stash.index,
            message: stash.message,
            branch,
            is_paseo,
        })
    });
    StashListResponse {
        r#type: Default::default(),
        payload: StashListResponsePayload {
            cwd: request.cwd,
            entries: entries.collect(),
            error,
            request_id: request.request_id,
        },
    }
}

async fn refresh(
    daemon: &Daemon,
    request: CheckoutRefreshRequest,
    by: Looker,
) -> CheckoutRefreshResponse {
    daemon.workspaces.look(&request.cwd, by);
    daemon.workspaces.read_again(&request.cwd).await;
    let folder = daemon.workspaces.absolute(&request.cwd);
    let state = daemon.workspaces.repository(&folder).await;
    daemon.code_hosts.forget(&folder);
    if let Ok(Some(state)) = &state {
        daemon.diffs.read_again(&state.root);
        daemon.code_hosts.ask_again(&folder, state).await;
    }
    let error = match state {
        Err(error) => Some(unknown(&error)),
        Ok(_) if !Path::new(&folder).exists() => Some(unknown(&Failure::NotStarted)),
        Ok(_) => None,
    };
    CheckoutRefreshResponse {
        r#type: Default::default(),
        payload: CheckoutRefreshResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}
