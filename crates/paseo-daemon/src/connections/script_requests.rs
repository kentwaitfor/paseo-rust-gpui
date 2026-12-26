//! Answers to requests about the scripts and services of a workspace.

use paseo_core::workspaces::Workspace;
use paseo_protocol::{
    SessionOutboundMessage as Answer, StartWorkspaceScriptRequest,
    StartWorkspaceScriptResponseMessage, StartWorkspaceScriptResponseMessagePayload,
    WorkspaceScriptLifecycle, WorkspaceScriptListRequest, WorkspaceScriptListResponseMessage,
    WorkspaceScriptListResponseMessagePayload as Payload, WorkspaceScriptPayload,
    WorkspaceScriptPayloadType, WorkspaceScriptStartRequest, WorkspaceScriptStartResponseMessage,
    WorkspaceScriptStopRequest, WorkspaceScriptStopResponseMessage,
    WorkspaceScriptTunnelCloseRequest, WorkspaceScriptTunnelCloseResponseMessage,
    WorkspaceScriptTunnelOpenRequest, WorkspaceScriptTunnelOpenResponseMessage,
};

use super::{Daemon, describe};
use crate::adapters::listening::Address;
use crate::scripts::{Home, ScriptError, usual_ports};
use crate::workspaces::Entry;

#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    #[error("Workspace not found: {0}")]
    NoWorkspace(String),
    #[error("{0}")]
    Blocked(String),
    #[error("Script '{0}' did not produce a status record")]
    NotShown(String),
    #[error("Service '{0}' is not running")]
    NotRunning(String),
    #[error("Tunnel providers are not available on this daemon")]
    NoTunnels,
    #[error(transparent)]
    Script(#[from] ScriptError),
}

async fn find(daemon: &Daemon, id: &str) -> Result<Entry, Refusal> {
    let entry = daemon.workspaces.find(id).await;
    entry.ok_or_else(|| Refusal::NoWorkspace(id.into()))
}

/// The scripts of a workspace.
pub async fn all(daemon: &Daemon, id: &str) -> Result<Vec<WorkspaceScriptPayload>, Refusal> {
    let entry = find(daemon, id).await?;
    let scripts = daemon.scripts.of(&entry.workspace).await;
    Ok(describe::scripts(scripts))
}

/// Starts a script and returns how it is now.
pub async fn started(
    daemon: &Daemon,
    id: &str,
    name: &str,
) -> Result<WorkspaceScriptPayload, Refusal> {
    let (workspace, _) = launch(daemon, id, name).await?;
    one(daemon, &workspace, name).await
}

/// Stops a script and returns how it is now.
pub async fn stopped(
    daemon: &Daemon,
    id: &str,
    name: &str,
) -> Result<WorkspaceScriptPayload, Refusal> {
    let entry = find(daemon, id).await?;
    daemon.scripts.stop(&daemon.terminals, id, name).await?;
    one(daemon, &entry.workspace, name).await
}

pub async fn list(daemon: &Daemon, request: WorkspaceScriptListRequest) -> Answer {
    let (scripts, error) = match all(daemon, &request.workspace_id).await {
        Ok(scripts) => (scripts, None),
        Err(error) => (vec![], Some(error.to_string())),
    };
    Answer::WorkspaceScriptListResponse(Box::new(WorkspaceScriptListResponseMessage {
        r#type: Default::default(),
        payload: Payload {
            request_id: request.request_id,
            workspace_id: request.workspace_id,
            script_name: None,
            script: None,
            scripts: Some(scripts),
            error,
        },
    }))
}

/// Returns the script's terminal.
async fn launch(
    daemon: &Daemon,
    workspace: &str,
    name: &str,
) -> Result<(Workspace, String), Refusal> {
    let Entry { workspace, git, .. } = find(daemon, workspace).await?;
    if let Some(source) = workspace.untrusted_source() {
        return Err(Refusal::Blocked(source.warning()));
    }
    let home = Home {
        workspace: workspace.workspace_id.clone(),
        folder: workspace.cwd.clone(),
        branch: git
            .and_then(|git| git.branch)
            .or_else(|| workspace.branch.clone()),
    };
    let listen = daemon.listen.parse::<Address>();
    let alone = listen.is_ok_and(|listen| listen.is_near());
    let usual = || {
        let settings = daemon.settings.saved();
        usual_ports(&settings.map_err(|error| format!("{error:#}"))?)
    };
    let started = daemon
        .scripts
        .start(&daemon.terminals, &home, name, alone, usual)
        .await;
    let terminal = started.inspect_err(|error| {
        tracing::error!(%error, script = name, "a script did not start");
    })?;
    Ok((workspace, terminal))
}

async fn one(
    daemon: &Daemon,
    workspace: &Workspace,
    name: &str,
) -> Result<WorkspaceScriptPayload, Refusal> {
    let scripts = daemon.scripts.of(workspace).await;
    let mut scripts = describe::scripts(scripts).into_iter();
    let script = scripts.find(|script| script.script_name == name);
    script.ok_or_else(|| Refusal::NotShown(name.into()))
}

/// The answer of older daemons, which only says where the script runs.
pub async fn start_old(daemon: &Daemon, request: StartWorkspaceScriptRequest) -> Answer {
    let started = launch(daemon, &request.workspace_id, &request.script_name).await;
    let (terminal_id, error) = match started {
        Ok((_, terminal)) => (Some(terminal), None),
        Err(error) => (None, Some(error.to_string())),
    };
    Answer::StartWorkspaceScriptResponse(Box::new(StartWorkspaceScriptResponseMessage {
        r#type: Default::default(),
        payload: StartWorkspaceScriptResponseMessagePayload {
            request_id: request.request_id,
            workspace_id: request.workspace_id,
            script_name: request.script_name,
            terminal_id,
            error,
        },
    }))
}

pub async fn start(daemon: &Daemon, request: WorkspaceScriptStartRequest) -> Answer {
    let started = started(daemon, &request.workspace_id, &request.script_name).await;
    Answer::WorkspaceScriptStartResponse(Box::new(WorkspaceScriptStartResponseMessage {
        r#type: Default::default(),
        payload: about_one(
            request.request_id,
            request.workspace_id,
            request.script_name,
            started,
        ),
    }))
}

pub async fn stop(daemon: &Daemon, request: WorkspaceScriptStopRequest) -> Answer {
    let stopped = stopped(daemon, &request.workspace_id, &request.script_name).await;
    Answer::WorkspaceScriptStopResponse(Box::new(WorkspaceScriptStopResponseMessage {
        r#type: Default::default(),
        payload: about_one(
            request.request_id,
            request.workspace_id,
            request.script_name,
            stopped,
        ),
    }))
}

/// This daemon has no tunnels, but says first what else is wrong, as Paseo does.
pub async fn open_tunnel(daemon: &Daemon, request: WorkspaceScriptTunnelOpenRequest) -> Answer {
    let refusal = match find(daemon, &request.workspace_id).await {
        Ok(entry) => match one(daemon, &entry.workspace, &request.script_name).await {
            Ok(script) if is_running_service(&script) => Refusal::NoTunnels,
            _ => Refusal::NotRunning(request.script_name.clone()),
        },
        Err(refusal) => refusal,
    };
    Answer::WorkspaceScriptTunnelOpenResponse(Box::new(WorkspaceScriptTunnelOpenResponseMessage {
        r#type: Default::default(),
        payload: about_one(
            request.request_id,
            request.workspace_id,
            request.script_name,
            Err(refusal),
        ),
    }))
}

/// No tunnel is ever open, so there is nothing to close.
pub async fn close_tunnel(daemon: &Daemon, request: WorkspaceScriptTunnelCloseRequest) -> Answer {
    let script = match find(daemon, &request.workspace_id).await {
        Ok(entry) => one(daemon, &entry.workspace, &request.script_name).await,
        Err(refusal) => Err(refusal),
    };
    Answer::WorkspaceScriptTunnelCloseResponse(Box::new(
        WorkspaceScriptTunnelCloseResponseMessage {
            r#type: Default::default(),
            payload: about_one(
                request.request_id,
                request.workspace_id,
                request.script_name,
                script,
            ),
        },
    ))
}

fn is_running_service(script: &WorkspaceScriptPayload) -> bool {
    script.r#type == Some(WorkspaceScriptPayloadType::Service)
        && script.lifecycle == WorkspaceScriptLifecycle::Running
        && script.port.is_some()
}

fn about_one(
    request_id: String,
    workspace_id: String,
    name: String,
    script: Result<WorkspaceScriptPayload, Refusal>,
) -> Payload {
    let (script, error) = match script {
        Ok(script) => (Some(script), None),
        Err(error) => (None, Some(error.to_string())),
    };
    Payload {
        request_id,
        workspace_id,
        script_name: Some(name),
        script: Some(script),
        scripts: None,
        error,
    }
}
