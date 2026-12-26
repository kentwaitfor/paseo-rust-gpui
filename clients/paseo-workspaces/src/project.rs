//! The projects of all daemons, and what is in them.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use paseo_client::chat::Time;
use paseo_client::directory::Workspaces;
use paseo_protocol::{
    CreationSnapshotWorkspace, WorkspaceProjectDescriptorPayload,
    WorkspaceProjectDescriptorPayloadProjectKind as Kind,
};

use crate::actions::Abilities;
use crate::activity::Activities;
use crate::arrangement::Sort;
use crate::collation::{by_name, by_text};
use crate::key::{HostId, ProjectHome, ProjectKey};
use crate::labels::Catalog;
use crate::workspace::Workspace;

/// The projects and workspaces of a daemon.
#[derive(Debug, Clone, Default)]
pub struct Told<'a> {
    pub projects: Vec<&'a WorkspaceProjectDescriptorPayload>,
    pub workspaces: Vec<&'a CreationSnapshotWorkspace>,
}

impl<'a> From<&'a Workspaces> for Told<'a> {
    fn from(all: &'a Workspaces) -> Self {
        Self {
            projects: all.projects().collect(),
            workspaces: all.iter().collect(),
        }
    }
}

/// A daemon, with what is known of it.
#[derive(Debug, Clone)]
pub struct Host<'a> {
    pub id: &'a HostId,
    /// What people call it.
    pub name: &'a str,
    /// `None` until it has told of them.
    pub told: Option<Told<'a>>,
    pub activities: &'a Activities,
    pub is_connected: bool,
    /// Whether it says when a workspace was made and last used. Assume it until it is known.
    pub has_times: bool,
    /// Whether it can add a workspace to any project. To one with Git, all of them can.
    pub adds_workspaces: bool,
    /// Whether it can make a workspace that belongs to no project.
    pub adds_loose_workspaces: bool,
    pub can: Abilities,
    /// The labels that its workspaces can have.
    pub labels: &'a Catalog,
    /// The user wants to archive these, and the daemon takes its time to look at them.
    pub archiving: &'a BTreeSet<String>,
    /// By the ids of the projects that it is about to remove.
    pub removing: &'a BTreeSet<String>,
}

/// A project as a daemon knows it, for its settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub key: ProjectKey,
    /// What the daemon calls it.
    pub id: String,
    pub name: String,
    /// The name that somebody gave it.
    pub own_name: Option<String>,
    /// The folder with its `paseo.json`.
    pub root: String,
    /// Whether somebody chose its icon.
    pub has_own_icon: bool,
}

/// All projects of a daemon, in the order of their names.
pub fn placed(host: &HostId, told: &Told<'_>) -> Vec<Placed> {
    let mut keys = Keys::new(told.projects.iter().copied());
    let keys = keys.of_host(host, told);
    let placed = told.projects.iter().map(|project| {
        let id = &*project.project_id;
        let mut own = told.workspaces.iter();
        let own = own.find(|workspace| workspace.project_id.as_deref() == Some(id));
        let root = own.and_then(|workspace| workspace.project_root_path.clone());
        let root = root.filter(|root| !root.is_empty());
        Placed {
            key: keys[id].clone(),
            id: id.into(),
            name: project.project_display_name.clone(),
            own_name: project.project_custom_name.clone().flatten(),
            root: root.unwrap_or_else(|| project.project_root_path.clone()),
            has_own_icon: matches!(project.project_custom_icon_revision, Some(Some(_))),
        }
    });
    let mut placed: Vec<_> = placed.collect();
    placed.sort_by(|a, b| by_name(&a.name, &b.name).then_with(|| by_text(&a.key.0, &b.key.0)));
    placed
}

/// Where the icon comes from that shows for each project: the first of its daemons that knows its
/// folder.
pub fn pictured(hosts: &[(HostId, Told<'_>)]) -> BTreeMap<ProjectKey, ProjectHome> {
    let all = hosts.iter().flat_map(|(_, told)| &told.projects);
    let mut keys = Keys::new(all.copied());
    let mut homes = BTreeMap::new();
    for (host, told) in hosts {
        let own = keys.of_host(host, told);
        for project in &told.projects {
            if !project.project_root_path.trim().is_empty() {
                let key = own[&*project.project_id].clone();
                homes.entry(key).or_insert_with(|| ProjectHome {
                    host: host.clone(),
                    id: project.project_id.clone(),
                });
            }
        }
    }
    homes
}

impl Host<'_> {
    /// For a menu. One without a name goes by its id.
    pub(crate) fn choice(&self) -> (HostId, String) {
        let name = Some(self.name.trim()).filter(|name| !name.is_empty());
        (self.id.clone(), name.unwrap_or(&self.id.0).to_owned())
    }

    /// The folder, if this machine can show it.
    pub(crate) fn near_folder(&self, folder: &str) -> Option<String> {
        let folder = folder.trim();
        (self.can.opens_folders && !folder.is_empty()).then(|| folder.to_owned())
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Project {
    pub(crate) key: ProjectKey,
    pub(crate) name: String,
    pub(crate) homes: Vec<ProjectHome>,
    pub(crate) near_folder: Option<String>,
    pub(crate) is_removing: bool,
    /// The one that it has by itself, also if the user gave it another.
    pub(crate) first_name: String,
    pub(crate) adds_workspaces: bool,
    pub(crate) workspaces: Vec<Arc<Workspace>>,
    has_own_name: bool,
}

/// Everything that there is, in order.
#[derive(Debug, Default)]
pub(crate) struct Everything {
    pub(crate) projects: Vec<Project>,
    /// What belongs to no project.
    pub(crate) loose: Vec<Arc<Workspace>>,
}

impl Everything {
    pub(crate) fn of(hosts: &[Host<'_>], sort: Option<Sort>) -> Self {
        let known = hosts
            .iter()
            .filter_map(|host| Some((host, host.told.as_ref()?)));
        let known: Vec<_> = known.collect();
        let (mut projects, keys) = merged(&known);
        let mut loose = vec![];
        for ((host, all), keys) in known.iter().zip(&keys) {
            for said in &all.workspaces {
                let activity = host.activities.get(said.id.trim());
                let own = |key| Arc::new(Workspace::new(said, host, key, activity));
                let Some(id) = said.project_id.as_deref() else {
                    loose.push(own(None));
                    continue;
                };
                // Without its project, it waits until the daemon tells of that.
                let key = keys.get(id);
                if let Some(project) = key.and_then(|key| projects.get_mut(key)) {
                    project.workspaces.push(own(key.cloned()));
                }
            }
        }
        let mut projects: Vec<Project> = projects.into_values().collect();
        projects
            .sort_by(|a, b| by_name(&a.name, &b.name).then_with(|| by_text(&a.key.0, &b.key.0)));
        for project in &mut projects {
            order(&mut project.workspaces, sort);
        }
        order(&mut loose, sort);
        Self { projects, loose }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.projects.is_empty() && self.loose.is_empty()
    }

    pub(crate) fn workspaces(&self) -> impl Iterator<Item = &Arc<Workspace>> {
        let in_projects = self.projects.iter().flat_map(|project| &project.workspaces);
        in_projects.chain(&self.loose)
    }

    /// Leaves out other workspaces, and projects that have only such. Those that have none at all
    /// stay with `keeps_empty`.
    pub(crate) fn keep(&mut self, wanted: impl Fn(&Workspace) -> bool, keeps_empty: bool) {
        self.projects.retain_mut(|project| {
            let was_empty = project.workspaces.is_empty();
            project.workspaces.retain(|workspace| wanted(workspace));
            keeps_empty && was_empty || !project.workspaces.is_empty()
        });
        self.loose.retain(|workspace| wanted(workspace));
    }
}

/// Puts projects that are the same on several daemons together. The keys are for each daemon, by the
/// ids that it uses.
pub(crate) fn merged<'a>(
    known: &[(&Host<'a>, &Told<'a>)],
) -> (
    BTreeMap<ProjectKey, Project>,
    Vec<BTreeMap<&'a str, ProjectKey>>,
) {
    let all = known.iter().flat_map(|(_, all)| &all.projects);
    let mut keys = Keys::new(all.copied());
    let mut projects = BTreeMap::new();
    // Projects of later daemons can have the same key, so all of them come first.
    let keys = known.iter().map(|(host, all)| {
        let own = keys.of_host(host.id, all);
        for project in &all.projects {
            add(&mut projects, &own[&*project.project_id], project, host);
        }
        own
    });
    let keys = keys.collect();
    (projects, keys)
}

fn add(
    projects: &mut BTreeMap<ProjectKey, Project>,
    key: &ProjectKey,
    said: &WorkspaceProjectDescriptorPayload,
    host: &Host<'_>,
) {
    let adds = host.adds_workspaces || said.project_kind == Kind::Git;
    let own_name = said.project_custom_name.clone().flatten();
    let has_own_name = own_name.as_ref().is_some_and(|name| !name.is_empty());
    let home = ProjectHome {
        host: host.id.clone(),
        id: said.project_id.clone(),
    };
    let near_folder = host.near_folder(&said.project_root_path);
    let is_removing = host.removing.contains(&said.project_id);
    let Some(known) = projects.get_mut(key) else {
        let project = Project {
            key: key.clone(),
            name: name_of(said),
            first_name: said.project_display_name.clone(),
            homes: vec![home],
            near_folder,
            is_removing,
            adds_workspaces: adds,
            workspaces: vec![],
            has_own_name,
        };
        projects.insert(key.clone(), project);
        return;
    };
    known.homes.push(home);
    known.near_folder = known.near_folder.take().or(near_folder);
    known.is_removing |= is_removing;
    known.adds_workspaces |= adds;
    if let Some(name) = own_name
        && has_own_name
        && !known.has_own_name
    {
        known.name = name;
        known.first_name.clone_from(&said.project_display_name);
        known.has_own_name = true;
    }
}

pub(crate) fn name_of(said: &WorkspaceProjectDescriptorPayload) -> String {
    let own = said.project_custom_name.clone().flatten();
    own.unwrap_or_else(|| said.project_display_name.clone())
}

/// Finds a key for each project. The same repository on two daemons gets the same.
pub(crate) struct Keys {
    taken: BTreeSet<String>,
}

impl Keys {
    pub(crate) fn new<'a>(
        all: impl Iterator<Item = &'a WorkspaceProjectDescriptorPayload>,
    ) -> Self {
        let shared = all.filter_map(shared_key).map(Into::into);
        Self {
            taken: shared.collect(),
        }
    }

    pub(crate) fn of_host<'a>(
        &mut self,
        host: &HostId,
        all: &Told<'a>,
    ) -> BTreeMap<&'a str, ProjectKey> {
        let mut counts = BTreeMap::new();
        for key in all.projects.iter().copied().filter_map(shared_key) {
            *counts.entry(key).or_insert(0) += 1;
        }
        let keys = all.projects.iter().map(|project| {
            let id = &*project.project_id;
            // Two copies of a repository on one daemon are two projects.
            let shared = shared_key(project).filter(|key| counts[key] == 1);
            let key = shared.map_or_else(|| self.own(host, id), Into::into);
            (id, ProjectKey(key))
        });
        keys.collect()
    }

    fn own(&mut self, host: &HostId, id: &str) -> String {
        let first = serde_json::json!([host.0, id]).to_string();
        let others = (0..).map(|n| serde_json::json!(["placement", host.0, id, n]).to_string());
        let mut keys = std::iter::once(first).chain(others);
        let key = keys.find(|key| !self.taken.contains(key));
        let key = key.expect("there is always one more");
        self.taken.insert(key.clone());
        key
    }
}

pub(crate) fn shared_key(project: &WorkspaceProjectDescriptorPayload) -> Option<&str> {
    project.project_key.as_deref().filter(|key| !key.is_empty())
}

fn order(workspaces: &mut [Arc<Workspace>], sort: Option<Sort>) {
    match sort {
        Some(sort) => workspaces.sort_by(|a, b| by_time(a, b, sort)),
        None => workspaces.sort_by(|a, b| by_name(&a.name, &b.name).then_with(|| by_key(a, b))),
    }
}

/// The latest first.
pub(crate) fn by_time(a: &Workspace, b: &Workspace, sort: Sort) -> Ordering {
    let time = |own: &Workspace| {
        let time = match sort {
            Sort::LastPrompt => own.last_prompt.or(own.created),
            _ => own.created,
        };
        time.unwrap_or(Time(0))
    };
    time(b).cmp(&time(a)).then_with(|| by_key(a, b))
}

pub(crate) fn by_key(a: &Workspace, b: &Workspace) -> Ordering {
    by_text(&a.key.to_string(), &b.key.to_string())
}
