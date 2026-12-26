//! Workspaces and agents as the command center lists them.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use paseo_archive::Found;
use paseo_client::chat::Time;
use paseo_client::directory::Turn;
use paseo_command_center::{Agent, Archived, ArchivedAgent, Hit, Workspace};
use paseo_command_center_entries::Paseo;
use paseo_workspaces::{
    Abilities, Catalog, Everywhere, HostId, ProjectKey, WorkspaceKey, own_title,
};
use paseo_workspaces_view::Picture;

use crate::known::{Hosts, key};

/// All workspaces that are not archived. What is typed changes nothing about them, so make them
/// again only when a host tells something new.
#[derive(Debug, Clone, Default)]
pub struct Rows {
    pub workspaces: Vec<Rc<Workspace<Paseo>>>,
    pub pictures: BTreeMap<WorkspaceKey, Picture>,
    everywhere: Everywhere,
    /// By their ids, if there is more than one.
    host_names: BTreeMap<HostId, String>,
}

/// Agents that say something about their workspace, with the latest first.
type Titled = HashMap<(HostId, String), Vec<Rc<Agent>>>;

impl Rows {
    pub fn of(hosts: &Hosts) -> Self {
        let names = hosts.0.iter();
        let names: BTreeMap<_, _> = names
            .map(|host| (host.id.clone(), host.name.clone()))
            .collect();
        let (labels, nothing) = (Catalog::default(), BTreeSet::new());
        let told: Vec<_> = hosts
            .0
            .iter()
            .map(|host| paseo_workspaces::Host {
                id: &host.id,
                told: Some((&host.directory.workspaces).into()),
                activities: &host.activities,
                is_connected: true,
                has_times: true,
                adds_workspaces: false,
                adds_loose_workspaces: false,
                can: Abilities::default(),
                name: &host.name,
                labels: &labels,
                // The original lists those, too, until the user agreed to it. Then they are gone from
                // the directory.
                archiving: &nothing,
                removing: &nothing,
            })
            .collect();
        let everywhere = Everywhere::of(&told, |host| names[host].clone());
        let shows_hosts = hosts.0.len() > 1;
        let mut agents = titled(hosts);
        let mut workspaces = vec![];
        let mut pictures = BTreeMap::new();
        for found in &everywhere.workspaces {
            let workspace = &found.workspace;
            if workspace.is_archiving {
                continue;
            }
            let key = workspace.key.clone();
            let host = names.get(&key.host).filter(|_| shows_hosts);
            let project = found.project.as_ref().map(|(_, name)| name);
            pictures.insert(
                key.clone(),
                Picture {
                    project: found.project.clone().map(|(key, name)| (key, name.into())),
                    state: Some(workspace.state),
                },
            );
            let id = (key.host.clone(), key.id.clone());
            workspaces.push(Rc::new(Workspace {
                key,
                title: found.title.clone(),
                subtitle: joined([host, project, workspace.branch.as_ref()]),
                change_request: found.change_request,
                active_at: found.since.map(|Time(at)| at),
                agents: agents.remove(&id).unwrap_or_default(),
                background: found.is_background,
            }));
        }
        Self {
            workspaces,
            pictures,
            everywhere,
            host_names: if shows_hosts { names } else { BTreeMap::new() },
        }
    }

    /// Something in the archive. Its picture comes to the others.
    pub fn found(
        &self,
        found: &Found<HostId>,
        pictures: &mut BTreeMap<WorkspaceKey, Picture>,
    ) -> Archived<Paseo> {
        match found {
            Found::Agent(agent) => {
                let title = agent.title.as_deref().filter(|title| !title.is_empty());
                Archived::Agent(Rc::new(ArchivedAgent {
                    workspace: key(&agent.place),
                    id: agent.id.clone(),
                    provider: agent.provider.clone(),
                    title: title.unwrap_or("New session").to_owned(),
                    archived_at: agent.archived_at,
                }))
            }
            Found::Workspace { workspace, through } => Archived::Workspace(Hit {
                workspace: self.archived(workspace, pictures),
                through: through.as_deref().and_then(from_archive),
            }),
        }
    }

    pub(crate) fn archived(
        &self,
        workspace: &paseo_archive::Workspace<HostId>,
        pictures: &mut BTreeMap<WorkspaceKey, Picture>,
    ) -> Rc<Workspace<Paseo>> {
        let key = key(&workspace.place);
        let project = workspace.project_id.as_deref().map(|id| {
            if let Some((key, name)) = self.everywhere.project(&key.host, id) {
                return (key.clone(), name.to_owned());
            }
            let name = workspace.project.as_ref().unwrap_or(&workspace.name);
            (ProjectKey(format!("archived:{key}")), name.clone())
        });
        let host = self.host_names.get(&key.host);
        let name = project.as_ref().map(|(_, name)| name);
        let subtitle = joined([host, name, workspace.branch.as_ref()]);
        let picture = Picture {
            project: project.map(|(key, name)| (key, name.into())),
            state: None,
        };
        pictures.insert(key.clone(), picture);
        let agents = workspace.agents.iter();
        Rc::new(Workspace {
            key,
            title: workspace.name.clone(),
            subtitle,
            change_request: None,
            active_at: Some(workspace.archived_at),
            agents: agents.filter_map(|agent| from_archive(agent)).collect(),
            background: false,
        })
    }
}

fn titled(hosts: &Hosts) -> Titled {
    let mut all: Vec<_> = hosts
        .0
        .iter()
        .flat_map(|host| host.directory.agents.iter().map(move |agent| (host, agent)))
        .filter(|(_, agent)| {
            let is_archived = matches!(&agent.said.archived_at, Some(Some(at)) if !at.is_empty());
            agent.said.background != Some(true) && !is_archived
        })
        .collect();
    all.sort_by_cached_key(|(_, agent)| {
        let is_idle = matches!(agent.turn, Turn::Idle { .. });
        (Reverse(Time::parse(&agent.said.updated_at)), is_idle)
    });
    let mut titled = Titled::new();
    for (host, agent) in all {
        let said = &agent.said;
        let workspace = said.workspace_id.as_deref().filter(|id| !id.is_empty());
        let title = said.title.as_deref().and_then(own_title);
        if let (Some(workspace), Some(title)) = (workspace, title) {
            let place = (host.id.clone(), workspace.to_owned());
            titled.entry(place).or_default().push(Rc::new(Agent {
                id: said.id.clone(),
                title,
                provider: said.provider.clone(),
            }));
        }
    }
    titled
}

fn from_archive(agent: &paseo_archive::Agent) -> Option<Rc<Agent>> {
    Some(Rc::new(Agent {
        id: agent.id.clone(),
        title: own_title(agent.title.as_deref()?)?,
        provider: agent.provider.clone(),
    }))
}

fn joined(parts: [Option<&String>; 3]) -> String {
    let parts = parts.into_iter().flatten().filter(|part| !part.is_empty());
    let parts: Vec<_> = parts.map(String::as_str).collect();
    parts.join(" · ")
}
