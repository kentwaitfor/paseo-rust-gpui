use std::collections::BTreeMap;
use std::rc::Rc;

use paseo_archive::{ArchivedAgent, Help, Known, Latest, LatestWorkspace, Lists, Place};
use paseo_client::directory::{Progress, Shown};
use paseo_protocol::CreationSnapshotWorkspace;
use paseo_workspaces::{Activities, HostId, WorkspaceKey};

/// A host that the user added, and all that is known of it.
#[derive(Debug, Clone)]
pub struct Host {
    pub id: HostId,
    /// What the user calls it.
    pub name: String,
    pub link: Link,
    pub can: Can,
    pub directory: Shown,
    pub activities: Rc<Activities>,
    /// What it archived last, from [`latest_workspaces`](crate::latest_workspaces). `None` until it
    /// has told it.
    pub latest_workspaces: Option<Rc<Latest<LatestWorkspace<HostId>>>>,
    /// The same of its agents, by the id of their workspace.
    pub latest_agents: BTreeMap<String, Rc<Latest<Rc<ArchivedAgent<HostId>>>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Away,
    Connecting,
    Connected,
}

/// What a host can do with its archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Can {
    pub(crate) workspaces: Lists,
    pub(crate) lists_agents: bool,
    pub(crate) tells_latest: bool,
    restores: bool,
}

/// All hosts, in the order in which the user has them.
#[derive(Debug, Clone, Default)]
pub struct Hosts(pub Vec<Host>);

impl Default for Can {
    fn default() -> Self {
        Self::NOTHING
    }
}

impl Can {
    /// Of a host that never said what it can do.
    pub const NOTHING: Self = Self {
        workspaces: Lists::Nothing,
        lists_agents: false,
        tells_latest: false,
        restores: false,
    };

    /// `has` tells whether the host has a feature, by its name in the protocol.
    pub fn of(has: impl Fn(&str) -> bool) -> Self {
        Self {
            workspaces: if has("workspaceArchiveList") {
                Lists::Workspaces
            } else if has("agentHistorySearch") {
                Lists::History
            } else {
                Lists::Nothing
            },
            lists_agents: has("archivedAgentsFilter"),
            tells_latest: has("archiveHeads"),
            restores: has("workspaceRecovery"),
        }
    }

    /// Whether it tells what it archived last without being asked.
    pub const fn tells_latest(self) -> bool {
        self.tells_latest
    }

    /// What it can do for a workspace that it does not list.
    pub const fn help(self) -> Help {
        Help {
            looks_up: matches!(self.workspaces, Lists::Workspaces),
            restores: self.restores,
        }
    }
}

impl Host {
    /// Whether it ever told its workspaces.
    pub(crate) fn has_told_workspaces(&self) -> bool {
        let directory = &self.directory;
        directory.workspaces_progress == Progress::Ready
            || directory.workspaces.iter().next().is_some()
    }

    /// Whether some of its workspaces or agents are still to come.
    pub(crate) fn is_loading(&self) -> bool {
        let directory = &self.directory;
        let agents = match directory.agents_progress {
            Progress::Loading => true,
            Progress::Ready => false,
            // The original goes on waiting after a failure, too, if there never were any.
            Progress::Waiting | Progress::Failed(_) => {
                self.link != Link::Away && directory.agents.iter().next().is_none()
            }
        };
        agents || self.link == Link::Connected && !self.has_told_workspaces()
    }

    pub(crate) fn workspace(&self, id: &str) -> Option<&CreationSnapshotWorkspace> {
        self.directory.workspaces.get(id)
    }
}

impl Hosts {
    pub(crate) fn get(&self, id: &HostId) -> Option<&Host> {
        self.0.iter().find(|host| host.id == *id)
    }

    fn workspace(&self, place: &Place<HostId>) -> Option<&CreationSnapshotWorkspace> {
        self.get(&place.host)?.workspace(&place.workspace)
    }
}

impl Known<HostId> for Hosts {
    fn hosts(&self) -> Vec<paseo_archive::Host<HostId>> {
        let connected = self.0.iter().filter(|host| host.link == Link::Connected);
        let hosts = connected.map(|host| paseo_archive::Host {
            id: host.id.clone(),
            workspaces: host.can.workspaces,
            lists_agents: host.can.lists_agents,
            tells_latest: host.can.tells_latest,
        });
        hosts.collect()
    }

    fn latest_workspaces(&self, host: &HostId) -> Option<Rc<Latest<LatestWorkspace<HostId>>>> {
        self.get(host)?.latest_workspaces.clone()
    }

    fn latest_agents(
        &self,
        place: &Place<HostId>,
    ) -> Option<Rc<Latest<Rc<ArchivedAgent<HostId>>>>> {
        let host = self.get(&place.host)?;
        host.latest_agents.get(&place.workspace).cloned()
    }

    fn has_workspace(&self, place: &Place<HostId>) -> bool {
        self.workspace(place).is_some()
    }

    fn has_agent(&self, host: &HostId, agent: &str) -> bool {
        let agent = self
            .get(host)
            .and_then(|host| host.directory.agents.get(agent));
        agent.is_some_and(|agent| matches!(agent.said.archived_at, None | Some(None)))
    }

    fn is_in_background(&self, place: &Place<HostId>) -> bool {
        let workspace = self.workspace(place);
        workspace.is_some_and(|workspace| workspace.background == Some(true))
    }
}

pub(crate) fn place(key: &WorkspaceKey) -> Place<HostId> {
    Place {
        host: key.host.clone(),
        workspace: key.id.clone(),
    }
}

pub(crate) fn key(place: &Place<HostId>) -> WorkspaceKey {
    WorkspaceKey {
        host: place.host.clone(),
        id: place.workspace.clone(),
    }
}
