//! Narrows the list to some daemons, projects and labels.

use std::borrow::Cow;
use std::collections::BTreeSet;

use crate::key::{HostId, ProjectKey};
use crate::labels::LabelKey;
use crate::project::{Everything, Host};
use crate::workspace::Workspace;

/// Workspaces to look for by their labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Labelled {
    /// Without any label.
    Not,
    With(LabelKey),
}

/// What the user wants to see. Without daemons these are all of them, and so are the projects and
/// labels.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub hosts: Vec<HostId>,
    pub projects: Vec<ProjectKey>,
    /// A workspace needs only one of them.
    pub labels: Vec<Labelled>,
}

impl Filter {
    /// Only this daemon, and everything on it, so that nothing hides what the user goes to there.
    pub fn focus(host: HostId) -> Self {
        Self {
            hosts: vec![host],
            ..Self::default()
        }
    }

    pub fn toggle_host(&mut self, host: &HostId) {
        toggle(&mut self.hosts, host);
    }

    /// Forgets daemons that the user removed. These have to be all that are left.
    pub fn retain_hosts(&mut self, left: &[HostId]) {
        self.hosts.retain(|host| left.contains(host));
    }

    /// The daemons to show. If none of the chosen ones is left, these are all.
    pub(crate) fn hosts_of<'a, 'h>(&self, all: &'a [Host<'h>]) -> Cow<'a, [Host<'h>]> {
        let chosen = all.iter().filter(|host| self.hosts.contains(host.id));
        let chosen: Vec<_> = chosen.cloned().collect();
        match chosen.is_empty() {
            true => all.into(),
            false => chosen.into(),
        }
    }

    /// Shows everything on the daemons that the user chose.
    pub fn clear(&mut self) {
        self.projects.clear();
        self.labels.clear();
    }

    pub fn toggle_project(&mut self, project: &ProjectKey) {
        toggle(&mut self.projects, project);
    }

    pub fn toggle_label(&mut self, label: &Labelled) {
        toggle(&mut self.labels, label);
    }

    /// Leaves out what is not there now. It stays in the arrangement, because it can come back with
    /// its daemon.
    pub(crate) fn active(&self, all: &Everything, hosts: &[Host<'_>]) -> Self {
        let is_there = |key: &ProjectKey| all.projects.iter().any(|own| own.key == *key);
        let known: BTreeSet<&LabelKey> = if self.labels.is_empty() {
            BTreeSet::new()
        } else {
            let used = all.workspaces().flat_map(|own| &own.label_keys);
            used.collect()
        };
        let is_known = |label: &Labelled| match label {
            Labelled::Not => true,
            Labelled::With(key) => {
                known.contains(key) || hosts.iter().any(|host| host.labels.has(key))
            }
        };
        let is_host = |id: &&HostId| hosts.iter().any(|host| host.id == *id);
        let own_hosts = self.hosts.iter().filter(is_host);
        let projects = self.projects.iter().filter(|key| is_there(key));
        let labels = self.labels.iter().filter(|label| is_known(label));
        Self {
            hosts: own_hosts.cloned().collect(),
            projects: projects.cloned().collect(),
            labels: labels.cloned().collect(),
        }
    }

    pub(crate) fn has_project(&self, project: &ProjectKey) -> bool {
        self.projects.is_empty() || self.projects.contains(project)
    }

    pub(crate) fn has_labels_of(&self, own: &Workspace) -> bool {
        let fits = |label: &Labelled| match label {
            Labelled::Not => own.label_keys.is_empty(),
            Labelled::With(key) => own.label_keys.contains(key),
        };
        self.labels.is_empty() || self.labels.iter().any(fits)
    }
}

fn toggle<T: Clone + PartialEq>(all: &mut Vec<T>, one: &T) {
    match all.iter().position(|own| own == one) {
        Some(place) => {
            all.remove(place);
        }
        None => all.push(one.clone()),
    }
}
