//! The list of workspaces.

use std::collections::HashSet;

use paseo_core::agents::Reach;
use paseo_protocol::{
    FetchAgentsRequestMessageSync, FetchWorkspacesRequestMessage, FetchWorkspacesResponseMessage,
    FetchWorkspacesResponseMessagePayload, FetchWorkspacesResponseMessagePayloadPageInfo,
    SessionOutboundMessage,
};

use super::{Lists, Workspace, number};
use crate::connections::agent_requests::ListError;
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, describe, requests, subscription_id};
use crate::workspaces::Filter;

impl Lists {
    /// A workspace as it is now, and the number of its last change.
    pub async fn workspace(&self, daemon: &Daemon, id: &str) -> (Option<Workspace>, i64) {
        let mut workspaces = self.workspaces.lock().await;
        let entry = daemon.workspaces.find(id).await;
        let Some(entry) = entry.filter(|entry| entry.active) else {
            return (None, number(workspaces.remove(id)));
        };
        let workspace = describe::listed(entry, &daemon.agents.all(true).await);
        let seq = workspaces.set(id, workspace.clone());
        (Some(workspace), number(seq))
    }
}

pub async fn answer(
    daemon: &Daemon,
    request: FetchWorkspacesRequestMessage,
    outbox: &Outbox,
) -> Result<SessionOutboundMessage, ListError> {
    let wanted = request.subscribe.as_ref();
    let id = wanted.map(|wanted| subscription_id::new(wanted.subscription_id.as_deref()));
    let filter = requests::wanted(daemon, &request, outbox);
    let count = request.sync.as_ref();
    let count = count.map(|_| daemon.lists.count(reach(&filter)));
    let (found, held) = match request.sync.clone() {
        Some(sync) => workspaces(daemon, request, id.clone(), &filter, &sync).await?,
        None => {
            let found = requests::fetch_workspaces(daemon, request, id.clone(), outbox).await?;
            let entries = found.payload.entries.iter();
            let held = entries.map(|workspace| workspace.id.clone()).collect();
            (found, held)
        }
    };
    if let Some(id) = id {
        outbox.follow_workspaces(id, filter, count, held);
    }
    Ok(SessionOutboundMessage::FetchWorkspacesResponse(Box::new(
        found,
    )))
}

/// How far a list of workspaces goes. Every client knows background workspaces.
fn reach(filter: &Filter) -> Reach {
    match filter.background {
        true => Reach::Everything,
        false => Reach::Nothing,
    }
}

/// Returns the ids of all workspaces that the client has then, too.
async fn workspaces(
    daemon: &Daemon,
    request: FetchWorkspacesRequestMessage,
    subscription: Option<String>,
    filter: &Filter,
    sync: &FetchAgentsRequestMessageSync,
) -> Result<(FetchWorkspacesResponseMessage, HashSet<String>), ListError> {
    if request.filter.is_some() {
        let need = "Sequenced workspace directory reads do not support filters.";
        return Err(ListError::Invalid(need));
    }
    let lists = &daemon.lists;
    let mut tracked = lists.workspaces.lock().await;
    let everything = Filter {
        background: true,
        ..Filter::default()
    };
    let found = daemon.workspaces.list(&everything).await;
    let shown = found.iter().map(|entry| entry.workspace.clone());
    daemon.workspaces.look_at(shown.collect());
    let agents = daemon.agents.all(true).await;
    let held = found.iter().filter(|entry| filter.fits(entry));
    let held = held
        .map(|entry| entry.workspace.workspace_id.clone())
        .collect();
    let found = found.into_iter().map(|entry| {
        let workspace = describe::listed(entry, &agents);
        (workspace.id.clone(), workspace)
    });
    tracked.set_all(found);
    let update = tracked.read(lists.after(sync, reach(filter)));
    drop(tracked);
    let meta = lists.meta(&update, reach(filter));
    let entries = update.entries.into_iter().map(|(seq, mut workspace)| {
        workspace.sync_seq = Some(number(seq));
        workspace
    });
    let shown = entries.filter(|workspace| filter.background || workspace.background != Some(true));
    let found = FetchWorkspacesResponseMessage {
        r#type: Default::default(),
        payload: FetchWorkspacesResponseMessagePayload {
            request_id: request.request_id,
            subscription_id: subscription.map(Some),
            entries: shown.collect(),
            empty_projects: Some(vec![]),
            page_info: FetchWorkspacesResponseMessagePayloadPageInfo {
                next_cursor: None,
                prev_cursor: None,
                has_more: false,
                total_count: None,
            },
            sync: Some(meta),
        },
    };
    Ok((found, held))
}
