//! What the command center asks a daemon, over the connection.

use std::pin::Pin;

use gpui::{App, Task};
use paseo_archive::Place;
use paseo_client::directory::{ArchiveWish, Wanted, WishNews};
use paseo_client::synced::{AgentArchive, WorkspaceArchive};
use paseo_command_center_contents::{Answer as Found, Ask, latest_agents, latest_workspaces};
use paseo_screens::{Answer, Hear, LatestAgents, LatestWorkspaces, SearchesArchive};
use paseo_workspaces::HostId;

use crate::daemon::Shared;

impl Shared {
    /// Whether it tells what it archived last, and who it is.
    fn tells_latest(&self) -> Option<HostId> {
        let server = self.client.status().server?;
        let id = server.can("archiveHeads").then(|| server.server_id.clone());
        id.map(HostId)
    }
}

impl SearchesArchive for Shared {
    fn find(&self, ask: Ask) -> Pin<Box<dyn Future<Output = Found>>> {
        let client = self.client.clone();
        Box::pin(async move {
            match ask {
                Ask::Workspaces(host, request, ticket) => {
                    let answer = client.ask(request).await;
                    Found::Workspaces(host, ticket, answer.map(|answer| answer.clone()))
                }
                Ask::Agents(place, request, ticket) => {
                    let answer = client.ask(request).await;
                    Found::Agents(place, ticket, answer.map(|answer| answer.clone()))
                }
                Ask::History(host, request, ticket) => {
                    let answer = client.ask(request).await;
                    Found::History(host, ticket, answer.map(|answer| answer.clone()))
                }
                Ask::Files(_, request, ticket) => {
                    let answer = client.ask(request).await;
                    Found::Files(ticket, answer.map(|answer| answer.clone()))
                }
            }
        })
    }

    fn follow_archive(&self, mut hear: Hear<LatestWorkspaces>, cx: &mut App) -> Task<()> {
        let Some(host) = self.tells_latest() else {
            return Task::ready(());
        };
        let mut told = self.client.sync(WorkspaceArchive);
        cx.spawn(async move |cx| {
            let mut next = Some(told.shown());
            while let Some(shown) = next {
                if let Some(list) = shown.list {
                    cx.update(|cx| hear(latest_workspaces(&host, &list), cx));
                }
                next = told.changed().await;
            }
        })
    }

    fn follow_archived_agents(
        &self,
        place: Place<HostId>,
        mut hear: Hear<LatestAgents>,
        cx: &mut App,
    ) -> Task<()> {
        if self.tells_latest().is_none() {
            return Task::ready(());
        }
        let workspace = place.workspace.clone();
        let mut told = self.client.sync(AgentArchive { workspace });
        cx.spawn(async move |cx| {
            let mut next = Some(told.shown());
            while let Some(shown) = next {
                if let Some(list) = shown.list {
                    cx.update(|cx| hear(latest_agents(&place, &list), cx));
                }
                next = told.changed().await;
            }
        })
    }

    fn restore_workspace(&self, workspace: &str) -> Answer<()> {
        let (client, workspace) = (self.client.clone(), workspace.to_owned());
        Box::pin(async move { client.restore_workspace(&workspace).await })
    }

    fn restore_agent(&self, agent: &str) -> Answer<bool> {
        let mut restoring = self.client.archive(ArchiveWish {
            at_once: true,
            shows: false,
            ..ArchiveWish::new(agent, Wanted::Active)
        });
        Box::pin(async move {
            let mut has_diverged = false;
            while let Some(news) = restoring.next().await {
                match news {
                    WishNews::Refused(why) => return Err(why),
                    WishNews::Diverged => has_diverged = true,
                    WishNews::Done | WishNews::Over => {}
                }
            }
            Ok(has_diverged)
        })
    }
}
