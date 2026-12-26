//! Projects and their workspaces.

use std::collections::BTreeMap;
use std::sync::Arc;

use paseo_protocol::{
    CreationSnapshotWorkspace, CreationSnapshotWorkspaceProjectKind,
    ProjectListResponseMessagePayloadSync, ProjectUpdateMessagePayload,
    ScriptStatusUpdateMessagePayload, WorkspaceProjectDescriptorPayload,
    WorkspaceProjectDescriptorPayloadProjectKind, WorkspaceUpdateMessagePayload,
};

pub(super) type Map<T> = Arc<BTreeMap<String, Arc<T>>>;

/// Copies share what is in them, so they cost little.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Workspaces {
    pub(super) workspaces: Map<CreationSnapshotWorkspace>,
    pub(super) projects: Map<WorkspaceProjectDescriptorPayload>,
    pending: BTreeMap<String, Pending>,
    next_intent: u64,
}

/// What the user wants of a workspace, before the daemon follows.
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// It is hidden at once, whatever the daemon still says of it.
    Archive,
    /// It is back at once, as it was before, also if the daemon still says that it is gone.
    Undo(Option<Box<CreationSnapshotWorkspace>>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntentId {
    workspace: String,
    number: u64,
}

#[derive(Debug, Clone, PartialEq)]
struct Pending {
    number: u64,
    wish: Wish,
}

#[derive(Debug, Clone, PartialEq)]
enum Wish {
    /// What is hidden, for when the daemon refuses.
    Archive(Option<Arc<CreationSnapshotWorkspace>>),
    Undo,
}

#[derive(Debug, Clone)]
pub(super) enum Change {
    Workspace(WorkspaceUpdateMessagePayload),
    Project(ProjectUpdateMessagePayload),
    Scripts(ScriptStatusUpdateMessagePayload),
}

impl Workspaces {
    /// These and no others, such as for a test of what shows them.
    pub fn new(
        projects: impl IntoIterator<Item = WorkspaceProjectDescriptorPayload>,
        workspaces: impl IntoIterator<Item = CreationSnapshotWorkspace>,
    ) -> Self {
        let projects = projects.into_iter();
        let projects = projects.map(|own| (own.project_id.clone(), Arc::new(own)));
        let workspaces = workspaces.into_iter();
        let workspaces = workspaces.map(|own| (own.id.clone(), Arc::new(own)));
        Self {
            projects: Arc::new(projects.collect()),
            workspaces: Arc::new(workspaces.collect()),
            ..Self::default()
        }
    }

    pub fn get(&self, id: &str) -> Option<&CreationSnapshotWorkspace> {
        self.workspaces.get(id).map(|workspace| &**workspace)
    }

    pub fn iter(&self) -> impl Iterator<Item = &CreationSnapshotWorkspace> {
        self.workspaces.values().map(|workspace| &**workspace)
    }

    pub fn project(&self, id: &str) -> Option<&WorkspaceProjectDescriptorPayload> {
        self.projects.get(id).map(|project| &**project)
    }

    pub fn projects(&self) -> impl Iterator<Item = &WorkspaceProjectDescriptorPayload> {
        self.projects.values().map(|project| &**project)
    }

    /// Takes the place of any earlier intent for the workspace.
    pub(super) fn intend(&mut self, workspace: &str, intent: Intent) -> IntentId {
        let id = IntentId {
            workspace: workspace.into(),
            number: self.next_intent,
        };
        self.next_intent += 1;
        let wish = match intent {
            Intent::Archive => Wish::Archive(self.remove(workspace)),
            Intent::Undo(before) => {
                if let Some(before) = before {
                    self.put_if_missing(Arc::new(*before));
                }
                Wish::Undo
            }
        };
        let number = id.number;
        self.pending
            .insert(workspace.into(), Pending { number, wish });
        id
    }

    /// The daemon agreed. Something archived stays hidden until the daemon also says it is gone.
    pub(super) fn agreed(&mut self, id: &IntentId) {
        if let Some(Pending {
            number,
            wish: Wish::Undo,
        }) = self.pending.get(&id.workspace)
            && *number == id.number
        {
            self.pending.remove(&id.workspace);
        }
    }

    /// The daemon did not do it, so everything is as before, unless there is a later intent.
    pub(super) fn refused(&mut self, id: &IntentId) {
        let pending = self.pending.get(&id.workspace);
        if pending.is_none_or(|pending| pending.number != id.number) {
            return;
        }
        match self.pending.remove(&id.workspace).map(|own| own.wish) {
            Some(Wish::Archive(Some(hidden))) => self.put_if_missing(hidden),
            Some(Wish::Undo) => {
                self.remove(&id.workspace);
            }
            Some(Wish::Archive(None)) | None => {}
        }
    }

    pub(super) fn put_if_missing(&mut self, workspace: Arc<CreationSnapshotWorkspace>) {
        if !self.workspaces.contains_key(&workspace.id) {
            Arc::make_mut(&mut self.workspaces).insert(workspace.id.clone(), workspace);
        }
    }

    fn remove(&mut self, workspace: &str) -> Option<Arc<CreationSnapshotWorkspace>> {
        self.workspaces.get(workspace)?;
        Arc::make_mut(&mut self.workspaces).remove(workspace)
    }

    fn wish(&self, workspace: &str) -> Option<&Wish> {
        self.pending.get(workspace).map(|pending| &pending.wish)
    }

    pub(super) fn put(&mut self, workspace: CreationSnapshotWorkspace) {
        let id = workspace.id.clone();
        Arc::make_mut(&mut self.workspaces).insert(id, Arc::new(workspace));
    }

    pub(super) fn put_project(&mut self, project: WorkspaceProjectDescriptorPayload) {
        let id = project.project_id.clone();
        Arc::make_mut(&mut self.projects).insert(id, Arc::new(project));
    }

    pub(super) fn remove_workspaces(&mut self, sync: &ProjectListResponseMessagePayloadSync) {
        for gone in &sync.removals {
            Arc::make_mut(&mut self.workspaces).remove(&gone.id);
        }
    }

    pub(super) fn remove_projects(&mut self, sync: &ProjectListResponseMessagePayloadSync) {
        for gone in &sync.removals {
            Arc::make_mut(&mut self.projects).remove(&gone.id);
        }
    }

    /// Shows what was kept, except where something newer is here already.
    pub(super) fn restore(&mut self, kept: &Self) {
        let mut all = kept.clone();
        let own = Arc::unwrap_or_clone(std::mem::take(&mut self.workspaces));
        Arc::make_mut(&mut all.workspaces).extend(own);
        let own = Arc::unwrap_or_clone(std::mem::take(&mut self.projects));
        Arc::make_mut(&mut all.projects).extend(own);
        self.replace(all);
    }

    /// Takes over a refreshed list, except where the user's own wish is newer.
    pub(super) fn replace(&mut self, refreshed: Self) {
        let mut workspaces = refreshed.workspaces;
        for (id, pending) in &self.pending {
            match pending.wish {
                Wish::Archive(_) => {
                    Arc::make_mut(&mut workspaces).remove(id);
                }
                Wish::Undo => {
                    if let Some(own) = self.workspaces.get(id) {
                        Arc::make_mut(&mut workspaces)
                            .entry(id.clone())
                            .or_insert_with(|| own.clone());
                    }
                }
            }
        }
        self.workspaces = workspaces;
        self.projects = refreshed.projects;
    }

    pub(super) fn apply(&mut self, change: Change) {
        match change {
            Change::Workspace(WorkspaceUpdateMessagePayload::Upsert(update)) => {
                if let Some(Wish::Archive(_)) = self.wish(&update.workspace.id) {
                    self.remove(&update.workspace.id);
                } else {
                    self.put(update.workspace);
                }
            }
            Change::Workspace(WorkspaceUpdateMessagePayload::Remove(gone)) => {
                match self.wish(&gone.id) {
                    Some(Wish::Undo) => return,
                    Some(Wish::Archive(_)) => {
                        self.pending.remove(&gone.id);
                    }
                    None => {}
                }
                self.remove(&gone.id);
                if let Some(project) = gone.empty_project {
                    self.put_project(project);
                }
                if let Some(project) = gone.removed_project_id {
                    Arc::make_mut(&mut self.projects).remove(&project);
                }
            }
            Change::Project(ProjectUpdateMessagePayload::Upsert(update)) => {
                for workspace in Arc::make_mut(&mut self.workspaces).values_mut() {
                    if workspace.project_id.as_ref() == Some(&update.project.project_id) {
                        rename(Arc::make_mut(workspace), &update.project);
                    }
                }
                self.put_project(update.project);
            }
            Change::Project(ProjectUpdateMessagePayload::Remove(gone)) => {
                Arc::make_mut(&mut self.projects).remove(&gone.project_id);
                Arc::make_mut(&mut self.workspaces)
                    .retain(|_, workspace| workspace.project_id.as_ref() != Some(&gone.project_id));
            }
            Change::Scripts(update) => {
                if self.workspaces.contains_key(&update.workspace_id)
                    && let Some(own) =
                        Arc::make_mut(&mut self.workspaces).get_mut(&update.workspace_id)
                {
                    Arc::make_mut(own).scripts = Some(update.scripts);
                }
            }
        }
    }
}

/// A workspace carries the name of its project along.
fn rename(workspace: &mut CreationSnapshotWorkspace, project: &WorkspaceProjectDescriptorPayload) {
    workspace.project_display_name = Some(project.project_display_name.clone());
    workspace.project_custom_name = project.project_custom_name.clone();
    workspace.project_custom_icon_revision = project.project_custom_icon_revision.clone();
    workspace.project_root_path = Some(project.project_root_path.clone());
    workspace.project_kind = Some(match project.project_kind {
        WorkspaceProjectDescriptorPayloadProjectKind::Git => {
            CreationSnapshotWorkspaceProjectKind::Git
        }
        WorkspaceProjectDescriptorPayloadProjectKind::NonGit => {
            CreationSnapshotWorkspaceProjectKind::NonGit
        }
        WorkspaceProjectDescriptorPayloadProjectKind::Directory => {
            CreationSnapshotWorkspaceProjectKind::Directory
        }
    });
}

/// The project that a workspace tells of, for daemons that do not list projects.
pub(super) fn project_of(
    workspace: &CreationSnapshotWorkspace,
) -> Option<WorkspaceProjectDescriptorPayload> {
    let id = workspace.project_id.clone()?;
    let folder = workspace.workspace_directory.clone().unwrap_or_default();
    Some(WorkspaceProjectDescriptorPayload {
        project_display_name: workspace
            .project_display_name
            .clone()
            .unwrap_or_else(|| id.clone()),
        project_id: id,
        project_key: None,
        project_custom_name: workspace.project_custom_name.clone(),
        project_custom_icon_revision: None,
        project_icon_revision: None,
        project_root_path: workspace.project_root_path.clone().unwrap_or(folder),
        project_kind: match workspace.project_kind {
            Some(CreationSnapshotWorkspaceProjectKind::Git) => {
                WorkspaceProjectDescriptorPayloadProjectKind::Git
            }
            Some(CreationSnapshotWorkspaceProjectKind::Directory) => {
                WorkspaceProjectDescriptorPayloadProjectKind::Directory
            }
            Some(CreationSnapshotWorkspaceProjectKind::NonGit) | None => {
                WorkspaceProjectDescriptorPayloadProjectKind::NonGit
            }
        },
        sync_seq: None,
    })
}
