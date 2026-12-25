//! The list of workspaces.

use std::collections::HashMap;

use paseo_core::agents::Reach;
use paseo_protocol::{
    FetchAgentsRequestMessageSync, FetchWorkspacesRequestMessage, FetchWorkspacesResponseMessage,
    FetchWorkspacesResponseMessagePayload, FetchWorkspacesResponseMessagePayloadPageInfo,
    SessionOutboundMessage,
};

use super::{Lists, Workspace, number};
use crate::connections::agent_requests::ListError;
use crate::connections::describe::Standings;
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, describe, requests, subscription_id};
use crate::scripts::Configured;
use crate::workspaces::Filter;

impl Lists {
    /// A workspace as it is now, and the number of its last change.
    pub async fn workspace(
        &self,
        daemon: &Daemon,
        id: &str,
        standings: &Standings,
    ) -> (Option<Workspace>, i64) {
        // Nobody has to wait for the disk.
        let configured = match daemon.workspaces.find(id).await {
            Some(entry) if entry.active => daemon.scripts.read([&*entry.workspace.cwd]).await,
            _ => Configured::default(),
        };
        let mut workspaces = self.workspaces.lock().await;
        let entry = daemon.workspaces.find(id).await;
        let Some(entry) = entry.filter(|entry| entry.active) else {
            standings.forget(id);
            return (None, number(workspaces.remove(id)));
        };
        let agents = daemon.agents.all(true).await;
        let terminals = daemon.terminals.all();
        let scripts = daemon.scripts.shown(&configured, &entry.workspace);
        let hosts = &daemon.code_hosts;
        let workspace = describe::listed(entry, scripts, &agents, &terminals, standings, hosts);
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
    let (found, told) = match request.sync.clone() {
        Some(sync) => workspaces(daemon, request, id.clone(), &filter, &sync, outbox).await?,
        None => {
            let found = requests::fetch_workspaces(daemon, request, id.clone(), outbox).await?;
            let entries = found.payload.entries.iter().cloned();
            let told = entries.map(|workspace| (workspace.id.clone(), workspace));
            let told = told.collect();
            (found, told)
        }
    };
    if let Some(id) = id {
        outbox.follow_workspaces(id, filter, count, told);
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

/// Returns all workspaces that the client has then, too.
async fn workspaces(
    daemon: &Daemon,
    request: FetchWorkspacesRequestMessage,
    subscription: Option<String>,
    filter: &Filter,
    sync: &FetchAgentsRequestMessageSync,
    outbox: &Outbox,
) -> Result<(FetchWorkspacesResponseMessage, HashMap<String, Workspace>), ListError> {
    if request.filter.is_some() {
        let need = "Sequenced workspace directory reads do not support filters.";
        return Err(ListError::Invalid(need));
    }
    let folders = daemon.workspaces.places().await.folders();
    let configured = daemon.scripts.read(folders.iter().map(String::as_str));
    let configured = configured.await;
    let lists = &daemon.lists;
    let mut tracked = lists.workspaces.lock().await;
    let everything = Filter {
        background: true,
        ..Filter::default()
    };
    let found = daemon.workspaces.list(&everything).await;
    let agents = daemon.agents.all(true).await;
    let terminals = daemon.terminals.all();
    let standings = &outbox.session.standings;
    standings.keep_only(&daemon.workspaces.active().await);
    let mut told = HashMap::new();
    let mut all = vec![];
    for entry in found {
        let fits = filter.fits(&entry);
        let scripts = daemon.scripts.shown(&configured, &entry.workspace);
        let hosts = &daemon.code_hosts;
        let workspace = describe::listed(entry, scripts, &agents, &terminals, standings, hosts);
        if fits {
            told.insert(workspace.id.clone(), workspace.clone());
        }
        all.push((workspace.id.clone(), workspace));
    }
    tracked.set_all(all);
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
    Ok((found, told))
}
