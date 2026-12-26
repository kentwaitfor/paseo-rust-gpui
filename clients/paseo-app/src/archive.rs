//! What the command center asks a daemon, over the connection.

use std::pin::Pin;

use gpui::{App, Task};
use paseo_archive::{Place, Verdict};
use paseo_client::synced::{AgentArchive, WorkspaceArchive};
use paseo_command_center_contents::{
    Answer as Found, Ask, found, inspect, latest_agents, latest_workspaces, look_up, verdict,
};
use paseo_screens::{Answer, Hear, KnowsArchived, LatestAgents, LatestWorkspaces, SearchesArchive};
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
        mut hear: Hear<Result<LatestAgents, String>>,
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
                let said = match (shown.error, shown.list) {
                    (Some(why), _) => Some(Err(why.to_string())),
                    (None, list) => list.map(|list| Ok(latest_agents(&place, &list))),
                };
                if let Some(said) = said {
                    cx.update(|cx| hear(said, cx));
                }
                next = told.changed().await;
            }
        })
    }

    fn restore_workspace(&self, workspace: &str) -> Answer<()> {
        let (client, workspace) = (self.client.clone(), workspace.to_owned());
        Box::pin(async move { client.restore_workspace(&workspace).await })
    }

    fn follow_plainness(&self, folder: &str, mut hear: Hear<bool>, cx: &mut App) -> Task<()> {
        let mut status = self.client.checkout(folder).status();
        cx.spawn(async move |cx| {
            let mut next = Some(status.shown());
            while let Some(shown) = next {
                if let Some(status) = shown.value {
                    let is_plain = status.git.is_none() && status.error.is_none();
                    cx.update(|cx| hear(is_plain, cx));
                }
                next = status.changed().await;
            }
        })
    }
}

impl KnowsArchived for Shared {
    fn look_up_archived(&self, workspace: &str) -> Answer<Option<i64>> {
        let (client, workspace) = (self.client.clone(), workspace.to_owned());
        Box::pin(async move {
            let answer = client.ask(look_up(&workspace)).await?;
            Ok(found(&answer, &workspace))
        })
    }

    fn inspect_archived(&self, workspace: &str) -> Answer<Verdict> {
        let (client, workspace) = (self.client.clone(), workspace.to_owned());
        Box::pin(async move {
            let answer = client.ask(inspect(&workspace)).await?;
            Ok(verdict(&answer))
        })
    }
}
