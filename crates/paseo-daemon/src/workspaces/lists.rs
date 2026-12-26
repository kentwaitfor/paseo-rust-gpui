//! Which workspaces and projects there are.

use std::collections::HashSet;
use std::sync::PoisonError;

use paseo_core::workspaces::{Project, Resident, Workspace, Workspaces};

use super::{Directory, Entry, Filter};
use crate::terminals::{Place, Places};

impl Directory {
    /// Workspaces that pass the filter, the newest first.
    pub async fn list(&self, filter: &Filter) -> Vec<Entry> {
        let known = self.known.lock().await;
        let listed = known.listed(true).into_iter();
        listed
            .map(|workspace| self.entry_of(&known, workspace))
            .filter(|entry| filter.fits(entry))
            .collect()
    }

    /// A workspace with its project.
    pub async fn find(&self, id: &str) -> Option<Entry> {
        self.entry(&*self.known.lock().await, id)
    }

    pub(super) fn entry(&self, known: &Workspaces, id: &str) -> Option<Entry> {
        let mut workspaces = known.workspaces.iter();
        let workspace = workspaces.find(|workspace| workspace.workspace_id == id)?;
        Some(self.entry_of(known, workspace))
    }

    fn entry_of(&self, known: &Workspaces, workspace: &Workspace) -> Entry {
        let id = &workspace.workspace_id;
        let project = workspace.project_id.as_deref();
        let (git, lines) = self.repositories.of(workspace);
        Entry {
            workspace: workspace.clone(),
            project: project.and_then(|id| known.project(id)).cloned(),
            git,
            lines,
            setup: self.setups.stage(workspace),
            active: known.is_active(workspace),
            back_since: None,
            archiving_at: {
                let archiving = self.archiving.lock();
                let archiving = archiving.unwrap_or_else(PoisonError::into_inner);
                archiving.get(id).cloned()
            },
        }
    }

    /// The active workspaces of a project, in the order in which they can be put away.
    pub async fn of_project(&self, id: &str) -> Vec<Workspace> {
        let known = self.known.lock().await;
        known.of_project(id).into_iter().cloned().collect()
    }

    /// The same in their usual order.
    pub async fn listed_of_project(&self, id: &str) -> Vec<Workspace> {
        let known = self.known.lock().await;
        known.listed_of_project(id).into_iter().cloned().collect()
    }

    /// The workspace of an agent that does not name one.
    pub async fn owner(&self, resident: &Resident) -> Option<String> {
        let known = self.known.lock().await;
        let owner = known.owner(resident, &self.user_home.to_string_lossy());
        owner.map(str::to_owned)
    }

    /// The ids of all workspaces that are not archived.
    pub async fn active(&self) -> HashSet<String> {
        let known = self.known.lock().await;
        let active = known.listed(true).into_iter();
        active
            .map(|workspace| workspace.workspace_id.clone())
            .collect()
    }

    /// The folders of all workspaces that are not archived.
    pub async fn places(&self) -> Places {
        let known = self.known.lock().await;
        let active = known.workspaces.iter().filter(|one| known.is_active(one));
        let place = |one: &Workspace| Place {
            workspace: one.workspace_id.clone(),
            folder: one.cwd.clone(),
        };
        Places::new(active.map(place).collect())
    }

    /// Whether an agent in this workspace has a place in lists. It has none after its workspace or
    /// the project of that was deleted.
    pub async fn has(&self, workspace: Option<&str>) -> bool {
        let Some(id) = workspace else { return false };
        placed(&*self.known.lock().await).any(|known| known == id)
    }

    /// The ids of all workspaces that [`Directory::has`].
    pub async fn all(&self) -> HashSet<String> {
        placed(&*self.known.lock().await)
            .map(str::to_owned)
            .collect()
    }

    /// The ids of the workspaces that only show when a client asks for them.
    pub async fn hidden(&self) -> HashSet<String> {
        let known = self.known.lock().await;
        let hidden = known.workspaces.iter().filter(|one| one.background);
        hidden.map(|one| one.workspace_id.clone()).collect()
    }

    /// How many projects and workspaces are not archived, and how many there are in all.
    pub async fn counts(&self) -> ((usize, usize), (usize, usize)) {
        let known = self.known.lock().await;
        let projects = known.projects.iter();
        let active = projects.filter(|project| project.archived_at.is_none());
        let workspaces = known.workspaces.iter();
        let in_use = workspaces.filter(|workspace| workspace.archived_at.is_none());
        (
            (active.count(), known.projects.len()),
            (in_use.count(), known.workspaces.len()),
        )
    }

    /// Every project that is not archived.
    pub async fn projects(&self) -> Vec<Project> {
        let known = self.known.lock().await;
        let active = known.projects.iter();
        active
            .filter(|project| project.archived_at.is_none())
            .cloned()
            .collect()
    }

    /// A project that is not archived.
    pub async fn project(&self, id: &str) -> Option<Project> {
        let known = self.known.lock().await;
        let project = known.project(id);
        project.filter(|one| one.archived_at.is_none()).cloned()
    }

    pub async fn project_or_archived(&self, id: &str) -> Option<Project> {
        self.known.lock().await.project(id).cloned()
    }

    /// The archived workspaces that can come back, with the names of their projects. One whose
    /// project was removed cannot.
    pub async fn away(&self) -> Vec<(Workspace, Option<String>)> {
        let known = self.known.lock().await;
        let away = known.workspaces.iter();
        away.filter(|one| one.archived_at.is_some())
            .filter_map(|one| {
                let project = match &one.project_id {
                    Some(id) => Some(known.project(id)?.name().to_owned()),
                    None => None,
                };
                Some((one.clone(), project))
            })
            .collect()
    }

    /// The projects that have no workspace which passes the filter's rule about the background.
    pub async fn empty_projects(&self, filter: &Filter) -> Vec<Project> {
        let known = self.known.lock().await;
        let empty = known.empty_projects(filter.background).into_iter();
        let wanted = filter.project.as_deref();
        empty
            .filter(|project| wanted.is_none_or(|id| id == project.project_id))
            .cloned()
            .collect()
    }
}

fn placed(known: &Workspaces) -> impl Iterator<Item = &str> {
    let whole = known.workspaces.iter().filter(|workspace| {
        let project = workspace.project_id.as_deref();
        project.is_none_or(|id| known.project(id).is_some())
    });
    whole.map(|workspace| &*workspace.workspace_id)
}
