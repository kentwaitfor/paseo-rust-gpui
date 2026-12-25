//! Narrows the list to some projects and labels.

use std::collections::BTreeSet;

use crate::key::ProjectKey;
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

/// What the user wants to see. Without projects these are all of them, and so are the labels.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub projects: Vec<ProjectKey>,
    /// A workspace needs only one of them.
    pub labels: Vec<Labelled>,
}

impl Filter {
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
        let projects = self.projects.iter().filter(|key| is_there(key));
        let labels = self.labels.iter().filter(|label| is_known(label));
        Self {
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
