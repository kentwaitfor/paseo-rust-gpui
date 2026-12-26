//! Requests about the commands that prepare new worktrees.

use std::sync::Arc;

use paseo_core::workspaces::Workspace;
use paseo_core::workspaces::setup::{Command, Setup, Stage};
use paseo_protocol::{
    SessionOutboundMessage as Answer, WorkspaceSetupProgressMessage,
    WorkspaceSetupProgressMessagePayload, WorkspaceSetupProgressMessagePayloadBlockedSource,
    WorkspaceSetupProgressMessagePayloadStatus, WorkspaceSetupRunRequest,
    WorkspaceSetupRunResponseMessage, WorkspaceSetupRunResponseMessagePayload,
    WorkspaceSetupSnapshot, WorkspaceSetupSnapshotBlockedSource, WorkspaceSetupSnapshotDetail,
    WorkspaceSetupSnapshotDetailCommandsItem,
    WorkspaceSetupSnapshotDetailCommandsItemStatus as CommandStatus, WorkspaceSetupSnapshotStatus,
    WorkspaceSetupStatusRequest, WorkspaceSetupStatusResponseMessage,
    WorkspaceSetupStatusResponseMessagePayload, WorkspaceSetupSubscribeRequest,
    WorkspaceSetupSubscribeResponse, WorkspaceSetupSubscribeResponsePayload,
};
use uuid::Uuid;

use super::Daemon;
use super::creations::Prepare;
use super::outbox::Outbox;
use super::provider_requests::Form;
use crate::agents::now;
use crate::setups::{self, SetupNews, Tools};

/// What clients hear that do not know that a setup can wait for the user.
const BLOCKED: &str = "Workspace setup is blocked pending approval of code from a fork pull request. \
                       Update Paseo to review and run setup.";

/// Prepares a new worktree in the background.
pub fn begin(daemon: &Arc<Daemon>, workspace: &Workspace) {
    let setups = &daemon.workspaces.setups;
    let id = &workspace.workspace_id;
    if workspace.untrusted_source().is_some() {
        setups.show(id, &Setup::of(workspace));
        return;
    }
    let turn = setups.begin(id);
    let (daemon, workspace) = (Arc::clone(daemon), workspace.clone());
    tokio::spawn(async move {
        let tools = Tools {
            setups: &daemon.workspaces.setups,
            configs: &daemon.scripts.configs,
            terminals: &daemon.terminals,
        };
        setups::run(tools, &workspace, turn).await;
    });
}

/// The same for a worktree that is not made yet.
pub fn later(daemon: &Arc<Daemon>) -> Prepare {
    let daemon = Arc::clone(daemon);
    Box::new(move |workspace| begin(&daemon, workspace))
}

/// How far the setup of a workspace came, and the number of the news about it.
async fn now_of(daemon: &Daemon, id: &str) -> (Option<Arc<Setup>>, u64) {
    let news = || daemon.workspaces.setups.of(id);
    if let Some(news) = news() {
        return (Some(news.setup), news.number);
    }
    let entry = daemon.workspaces.find(id).await;
    if let Some(news) = news() {
        return (Some(news.setup), news.number);
    }
    let blocked = entry.map(|entry| Setup::of(&entry.workspace));
    let blocked = blocked.filter(|setup| setup.stage == Stage::Blocked);
    (blocked.map(Arc::new), 0)
}

pub async fn status(
    daemon: &Daemon,
    request: WorkspaceSetupStatusRequest,
    outbox: &Outbox,
) -> Answer {
    let (setup, _) = now_of(daemon, &request.workspace_id).await;
    let snapshot = setup.map(|setup| snapshot(&for_client(&setup, outbox.form)));
    Answer::WorkspaceSetupStatusResponse(Box::new(WorkspaceSetupStatusResponseMessage {
        r#type: Default::default(),
        payload: WorkspaceSetupStatusResponseMessagePayload {
            request_id: request.request_id,
            workspace_id: request.workspace_id,
            snapshot,
        },
    }))
}

#[derive(Debug, thiserror::Error)]
#[error("{0} observation requires owned subscriptions")]
pub struct NeedsNewer(pub &'static str);

pub async fn subscribe(
    daemon: &Daemon,
    request: WorkspaceSetupSubscribeRequest,
    outbox: &Outbox,
) -> Result<Answer, NeedsNewer> {
    if !outbox.form.setups || outbox.form.old.is_some() {
        return Err(NeedsNewer("Workspace setup"));
    }
    let (setup, number) = now_of(daemon, &request.workspace_id).await;
    let id = Uuid::new_v4().to_string();
    outbox.follow_setup(id.clone(), request.workspace_id.clone(), number);
    let payload = WorkspaceSetupSubscribeResponsePayload {
        request_id: request.request_id,
        subscription_id: Some(id),
        workspace_id: request.workspace_id,
        snapshot: setup.map(|setup| snapshot(&setup)),
    };
    Ok(Answer::WorkspaceSetupSubscribeResponse(Box::new(
        WorkspaceSetupSubscribeResponse {
            r#type: Default::default(),
            payload,
        },
    )))
}

/// The user allows the code of somebody else to run, so the setup can begin.
pub async fn run(daemon: &Arc<Daemon>, request: WorkspaceSetupRunRequest) -> Answer {
    let id = request.workspace_id;
    let (started, error) = match daemon.workspaces.trust(&id, &now()).await {
        Ok(workspace) => {
            if let Some(workspace) = &workspace {
                begin(daemon, workspace);
            }
            (workspace.is_some(), None)
        }
        Err(error) => (false, Some(error.to_string())),
    };
    Answer::WorkspaceSetupRunResponse(Box::new(WorkspaceSetupRunResponseMessage {
        r#type: Default::default(),
        payload: WorkspaceSetupRunResponseMessagePayload {
            request_id: request.request_id,
            workspace_id: id,
            started,
            error,
        },
    }))
}

/// Older clients see a setup that waits for the user as one that failed.
fn for_client(setup: &Setup, form: Form) -> Setup {
    let mut setup = setup.clone();
    if setup.stage == Stage::Blocked && !form.blocked_setups {
        setup.fail(BLOCKED.into());
    }
    setup
}

fn snapshot(setup: &Setup) -> WorkspaceSetupSnapshot {
    let commands = setup.commands.iter().enumerate();
    let (commands, cut): (Vec<_>, Vec<_>) = commands.map(command).unzip();
    let source = setup.blocked_by.as_ref();
    WorkspaceSetupSnapshot {
        status: match setup.stage {
            Stage::Running => WorkspaceSetupSnapshotStatus::Running,
            Stage::Completed => WorkspaceSetupSnapshotStatus::Completed,
            Stage::Failed => WorkspaceSetupSnapshotStatus::Failed,
            Stage::Blocked => WorkspaceSetupSnapshotStatus::Blocked,
        },
        detail: WorkspaceSetupSnapshotDetail {
            r#type: Default::default(),
            worktree_path: setup.root.clone(),
            branch_name: setup.branch.clone(),
            // Every command has its own.
            log: String::new(),
            commands,
            truncated: cut.contains(&true).then_some(true),
        },
        error: setup.error.clone(),
        blocked_source: source.map(|source| WorkspaceSetupSnapshotBlockedSource {
            kind: Default::default(),
            forge: source.forge().to_owned(),
            number: i64::try_from(source.number()).unwrap_or(i64::MAX),
            head_repository: source.head_repository().to_owned(),
        }),
    }
}

/// Also says whether something is missing in the middle of what it wrote.
fn command(
    (index, command): (usize, &Command),
) -> (WorkspaceSetupSnapshotDetailCommandsItem, bool) {
    let (log, is_cut) = command.log.shown();
    let took = (command.took.as_secs_f64() * 1000.0).floor();
    let described = WorkspaceSetupSnapshotDetailCommandsItem {
        index: i64::try_from(index + 1).unwrap_or(i64::MAX),
        command: command.line.clone(),
        cwd: command.folder.clone(),
        log: Some(log),
        status: match command.code {
            None => CommandStatus::Running,
            Some(0) => CommandStatus::Completed,
            Some(_) => CommandStatus::Failed,
        },
        exit_code: command.code.map(|code| f64::from(code).into()),
        duration_ms: (took > 0.0).then(|| took.into()),
    };
    (described, is_cut)
}

/// The news about a setup for each of these subscriptions. Old clients have one without a name.
pub fn progress(news: &SetupNews, form: Form, followers: Vec<Option<String>>) -> Vec<Answer> {
    if followers.is_empty() {
        return vec![];
    }
    let WorkspaceSetupSnapshot {
        status,
        detail,
        error,
        blocked_source,
    } = snapshot(&for_client(&news.setup, form));
    let payload = WorkspaceSetupProgressMessagePayload {
        subscription_id: None,
        workspace_id: news.workspace.clone(),
        status: match status {
            WorkspaceSetupSnapshotStatus::Running => {
                WorkspaceSetupProgressMessagePayloadStatus::Running
            }
            WorkspaceSetupSnapshotStatus::Completed => {
                WorkspaceSetupProgressMessagePayloadStatus::Completed
            }
            WorkspaceSetupSnapshotStatus::Failed => {
                WorkspaceSetupProgressMessagePayloadStatus::Failed
            }
            WorkspaceSetupSnapshotStatus::Blocked => {
                WorkspaceSetupProgressMessagePayloadStatus::Blocked
            }
        },
        detail,
        error,
        blocked_source: blocked_source.map(|source| {
            WorkspaceSetupProgressMessagePayloadBlockedSource {
                kind: Default::default(),
                forge: source.forge,
                number: source.number,
                head_repository: source.head_repository,
            }
        }),
    };
    let message = |subscription_id| {
        Answer::WorkspaceSetupProgress(Box::new(WorkspaceSetupProgressMessage {
            r#type: Default::default(),
            payload: WorkspaceSetupProgressMessagePayload {
                subscription_id,
                ..payload.clone()
            },
        }))
    };
    followers.into_iter().map(message).collect()
}
