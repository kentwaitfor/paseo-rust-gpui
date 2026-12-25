//! Which terminals there are.

use std::time::SystemTime;

use paseo_protocol::{
    ListTerminalsRequest, ListTerminalsResponse, ListTerminalsResponsePayload,
    ListTerminalsResponsePayloadTerminalsItem, SessionOutboundMessage, SubscribeTerminalsRequest,
    TerminalActivity, TerminalActivityAttentionReason as Reason, TerminalActivityState as State,
    TerminalsChanged, TerminalsChangedPayload, TerminalsChangedPayloadTerminalsItem,
};
use paseo_terminals::{Activity, Attention, Working};

use crate::connections::Daemon;
use crate::connections::agent_requests::ListError;
use crate::connections::outbox::{Outbox, TerminalFilter, WantedTerminals};
use crate::terminals::Shown;

pub async fn answer(
    daemon: &Daemon,
    request: SubscribeTerminalsRequest,
    outbox: &Outbox,
) -> Result<SessionOutboundMessage, ListError> {
    if let Some(newer) = daemon.terminals.newer() {
        return Err(newer.clone().into());
    }
    let filter = TerminalFilter {
        cwd: request.cwd,
        workspace: request.workspace_id,
    };
    let wanted = outbox.follow_terminals(filter);
    Ok(terminals_changed(daemon, wanted, request.request_id, outbox).await)
}

/// The list as it is now. `request_id` is only for the first one.
pub async fn terminals_changed(
    daemon: &Daemon,
    wanted: WantedTerminals,
    request_id: Option<String>,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let is_old = outbox.form.old.is_some();
    let terminals = list(daemon, &wanted.filter).await;
    let WantedTerminals {
        id,
        filter: TerminalFilter { cwd, workspace },
    } = wanted;
    let item = |shown: Shown| TerminalsChangedPayloadTerminalsItem {
        created_at: Some(Some(time(shown.opened.created))),
        is_script: Some(is_script(daemon, &shown)),
        id: shown.opened.id.to_string(),
        name: shown.opened.name,
        // The client knows the folder that it asked for.
        cwd: cwd.is_none().then_some(shown.opened.cwd),
        workspace_id: Some(shown.opened.workspace),
        title: shown.title,
        activity: Some(shown.activity.map(activity)),
    };
    let terminals = terminals.into_iter().map(item).collect();
    let changed = TerminalsChanged {
        r#type: Default::default(),
        payload: TerminalsChangedPayload {
            subscription_id: (!is_old).then_some(id),
            request_id: request_id.filter(|id| !id.is_empty()),
            workspace_id: workspace.filter(|_| !is_old),
            cwd,
            terminals,
        },
    };
    SessionOutboundMessage::TerminalsChanged(Box::new(changed))
}

pub async fn once(daemon: &Daemon, request: ListTerminalsRequest) -> SessionOutboundMessage {
    // The folder does not matter if the client names a workspace.
    let filter = match request.workspace_id {
        Some(workspace) => TerminalFilter {
            cwd: None,
            workspace: Some(workspace),
        },
        None => TerminalFilter {
            cwd: request.cwd.clone(),
            workspace: None,
        },
    };
    let item = |shown: Shown| ListTerminalsResponsePayloadTerminalsItem {
        created_at: Some(Some(time(shown.opened.created))),
        is_script: Some(is_script(daemon, &shown)),
        id: shown.opened.id.to_string(),
        name: shown.opened.name,
        cwd: Some(shown.opened.cwd),
        workspace_id: Some(shown.opened.workspace),
        title: shown.title,
        activity: Some(shown.activity.map(activity)),
    };
    let terminals = list(daemon, &filter).await.into_iter();
    let response = ListTerminalsResponse {
        r#type: Default::default(),
        payload: ListTerminalsResponsePayload {
            cwd: request.cwd,
            terminals: terminals.map(item).collect(),
            request_id: request.request_id,
        },
    };
    SessionOutboundMessage::ListTerminalsResponse(Box::new(response))
}

async fn list(daemon: &Daemon, filter: &TerminalFilter) -> Vec<Shown> {
    let mut found = match &filter.cwd {
        None => daemon.terminals.all(),
        Some(cwd) => {
            let places = daemon.workspaces.places().await;
            let mut below = daemon.terminals.below(cwd);
            below.retain(|one| places.lists(cwd, &one.opened.cwd));
            below
        }
    };
    if let Some(workspace) = &filter.workspace {
        found.retain(|one| one.opened.workspace == *workspace);
    }
    found
}

fn is_script(daemon: &Daemon, one: &Shown) -> bool {
    let of_scripts = &daemon.scripts;
    of_scripts.has_terminal(&one.opened.workspace, &one.opened.id)
}

fn time(time: SystemTime) -> String {
    let time = jiff::Timestamp::try_from(time);
    format!("{:.3}", time.unwrap_or_default())
}

fn activity(activity: Activity) -> TerminalActivity {
    let (state, reason) = match activity.working {
        Working::Yes => (State::Working, None),
        Working::No(None) => (State::Idle, None),
        Working::No(Some(Attention::Finished)) => (State::Idle, Some(Reason::Finished)),
        Working::No(Some(Attention::NeedsInput)) => (State::Idle, Some(Reason::NeedsInput)),
    };
    let since = activity.since.duration_since(SystemTime::UNIX_EPOCH);
    let since = since.unwrap_or_default().as_millis();
    TerminalActivity {
        state: Some(state),
        attention_reason: Some(reason),
        changed_at: (since as f64).into(),
    }
}
