//! Projects, and the workspaces in them. A workspace is a folder that agents work in.
//!
//! Times are text such as `2026-12-24T04:12:40.123Z`, as Paseo saves them, so they sort as text.

pub mod labels;
pub mod naming;
mod older;
mod remote;
pub mod setup;
mod taking;
pub mod watching;
mod worktrees;

use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::git::Source;

pub use older::Resident;
pub use remote::project_key;
pub use taking::Taken;
pub use worktrees::NewWorktree;

/// What Git says about a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checkout {
    None,
    Git {
        root: String,
        /// `None` when no branch is checked out.
        branch: Option<String>,
        /// The address of `origin`.
        remote: Option<String>,
        /// The repository's first folder, if this one is an extra worktree of it.
        main_root: Option<String>,
        /// Paseo treats it as a worktree of its own, and deletes it with its last workspace.
        ours: Option<Ours>,
    },
}

/// What is known about a worktree that is one of Paseo's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ours {
    /// The full name of what it is compared with. Without one, it is the repository's main branch.
    pub base: Option<String>,
    /// Whose code is in it, if the user does not trust it.
    pub untrusted: Option<Source>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectKind {
    Git,
    NonGit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceKind {
    LocalCheckout,
    Worktree,
    Directory,
}

/// A project as saved in `projects.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub project_id: String,
    pub root_path: String,
    pub kind: ProjectKind,
    pub display_name: String,
    /// The same for every copy of a repository, so that hosts can be compared.
    #[serde(default)]
    pub project_key: Option<String>,
    /// The name the user gave it.
    #[serde(default)]
    pub custom_name: Option<String>,
    #[serde(default)]
    pub custom_icon_revision: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub archived_at: Option<String>,
    /// Fields this version does not know, saved again as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Project {
    pub fn name(&self) -> &str {
        self.custom_name.as_deref().unwrap_or(&self.display_name)
    }
}

/// A workspace as saved in `workspaces.v2.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    /// The workspace of the agent that made this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_workspace_id: Option<String>,
    pub workspace_id: String,
    pub project_id: Option<String>,
    pub cwd: String,
    pub kind: WorkspaceKind,
    pub display_name: String,
    /// The name the user gave it.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub worktree_root: Option<String>,
    #[serde(default)]
    pub base_branch: Option<String>,
    #[serde(default)]
    pub is_paseo_owned_worktree: bool,
    #[serde(default)]
    pub is_paseo_owned_directory: bool,
    #[serde(default)]
    pub main_repo_root: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub archived_at: Option<String>,
    #[serde(default)]
    pub auto_archived_change_request_url: Option<String>,
    #[serde(default)]
    pub pinned_at: Option<String>,
    #[serde(default)]
    pub metadata: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// Hidden from lists unless a client asks for it.
    #[serde(default)]
    pub background: bool,
    /// Fields this version does not know, saved again as they came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What a worktree was at when its workspace was archived. Only that needs it.
const HEAD: &str = "head";

impl Workspace {
    /// What its worktree was at when it was archived: the full name of a branch, or a commit.
    pub fn head(&self) -> Option<&str> {
        let head = self.extra.get(HEAD)?.as_str()?;
        Some(head).filter(|head| !head.is_empty())
    }

    pub fn name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.display_name)
    }

    /// Takes over what Git says now. Returns whether anything changed.
    fn follow(&mut self, checkout: &Checkout, now: &str) -> bool {
        let seen = Placement::of(&self.cwd, checkout);
        let known = Placement {
            kind: self.kind,
            branch: self.branch.take(),
            worktree_root: self.worktree_root.take(),
            main_repo_root: self.main_repo_root.take(),
            is_ours: self.is_paseo_owned_worktree,
        };
        let changed = seen != known;
        self.kind = seen.kind;
        self.branch = seen.branch;
        self.worktree_root = seen.worktree_root;
        self.main_repo_root = seen.main_repo_root;
        self.is_paseo_owned_worktree = seen.is_ours;
        if changed {
            self.updated_at = now.into();
        }
        changed
    }
}

#[derive(PartialEq)]
struct Placement {
    kind: WorkspaceKind,
    branch: Option<String>,
    worktree_root: Option<String>,
    main_repo_root: Option<String>,
    is_ours: bool,
}

impl Placement {
    fn of(cwd: &str, checkout: &Checkout) -> Self {
        match checkout {
            Checkout::None => Self {
                kind: WorkspaceKind::Directory,
                branch: None,
                worktree_root: None,
                main_repo_root: None,
                is_ours: false,
            },
            Checkout::Git {
                root,
                branch,
                main_root,
                ours,
                ..
            } => {
                let root = if root.is_empty() { cwd } else { root };
                // A whole repository in the folder of Paseo's worktrees counts as one of them, as in Paseo.
                let itself = || ours.is_some().then(|| root.to_owned());
                let main_repo_root = main_root.clone().or_else(itself);
                Self {
                    kind: match main_repo_root {
                        Some(_) => WorkspaceKind::Worktree,
                        None => WorkspaceKind::LocalCheckout,
                    },
                    branch: branch.clone(),
                    worktree_root: Some(root.to_owned()),
                    main_repo_root,
                    is_ours: ours.is_some(),
                }
            }
        }
    }
}

/// A folder to open, and what the daemon found out about it.
#[derive(Debug)]
pub struct Folder<'a> {
    /// An absolute path without `..` or a slash at the end.
    pub path: &'a str,
    /// The same folder with every link followed.
    pub real_path: &'a str,
    pub checkout: &'a Checkout,
    pub managed: Managed,
}

/// Where a folder is, seen from the one where Paseo makes folders for workspaces. A new workspace
/// in there gets no project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Managed {
    Outside,
    /// Paseo made it for a workspace, and deletes it with the last one.
    Made,
    /// Somewhere in a folder that Paseo made.
    Below,
}

/// Every project and workspace the daemon knows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Workspaces {
    pub projects: Vec<Project>,
    pub workspaces: Vec<Workspace>,
}

/// What opening a folder needs from outside.
pub struct Surroundings<'a> {
    pub server_id: &'a str,
    pub now: &'a str,
    /// Eight random bytes as hex.
    pub random_id: &'a dyn Fn() -> String,
}

/// What a client chose for a workspace of its own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wishes {
    /// Without one, the daemon chooses.
    pub id: Option<String>,
    pub title: Option<String>,
    /// Without one, the project at the folder, or a new one.
    pub project: Option<String>,
    pub metadata: Map<String, Value>,
    /// Without a choice, as in the workspace that it is made from.
    pub background: Option<bool>,
    /// The workspace of the agent that asks for this one.
    pub parent: Option<String>,
    /// Its first agent starts at once, so clients see it as running before that agent is there.
    pub expects_agent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CreateError {
    #[error("Unknown project: {0}")]
    UnknownProject(String),
    #[error("Archived project: {0}")]
    ArchivedProject(String),
    #[error("Caller workspace {0} not found")]
    NoParent(String),
    #[error("A workspace cannot be its own parent")]
    OwnParent,
    #[error("Cannot create a worktree from a projectless managed workspace directory")]
    FromManaged,
    #[error("Cannot create a worktree from a projectless workspace without an explicit projectId")]
    FromProjectless,
}

impl Workspaces {
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects
            .iter()
            .find(|project| project.project_id == id)
    }

    /// Whether neither the workspace nor its project is archived.
    pub fn is_active(&self, workspace: &Workspace) -> bool {
        let project = workspace.project_id.as_deref();
        workspace.archived_at.is_none()
            && project.is_none_or(|id| self.project(id).is_some_and(|p| p.archived_at.is_none()))
    }

    /// Projects that have no workspace to show.
    pub fn empty_projects(&self, background: bool) -> Vec<&Project> {
        let used: HashSet<_> = self
            .listed(background)
            .into_iter()
            .filter_map(|workspace| workspace.project_id.as_deref())
            .collect();
        let active = self.projects.iter().filter(|one| one.archived_at.is_none());
        active
            .filter(|project| !used.contains(&*project.project_id))
            .collect()
    }

    /// The active workspaces of a project, those in the deepest folders first. So nothing is put
    /// away before what is inside it.
    pub fn of_project(&self, id: &str) -> Vec<&Workspace> {
        let mut found = self.listed_of_project(id);
        let depth = |one: &Workspace| one.cwd.split('/').filter(|part| !part.is_empty()).count();
        found.sort_by_key(|one| std::cmp::Reverse((depth(one), one.cwd.len())));
        found
    }

    /// The active workspaces of a project in their usual order.
    pub fn listed_of_project(&self, id: &str) -> Vec<&Workspace> {
        let here = |one: &&Workspace| one.project_id.as_deref() == Some(id) && self.is_active(one);
        self.workspaces.iter().filter(here).collect()
    }

    /// Puts a workspace away. `head` is what its worktree was at: the full name of a branch, or a commit.
    /// `false` if there is no such workspace, or if it is away already.
    pub fn archive(&mut self, id: &str, now: &str, head: Option<String>) -> bool {
        let mut active = self.workspaces.iter_mut();
        let active = active.find(|one| one.workspace_id == id && one.archived_at.is_none());
        let Some(workspace) = active else {
            return false;
        };
        workspace.archived_at = Some(now.into());
        workspace.updated_at = now.into();
        match head {
            Some(head) => workspace.extra.insert(HEAD.into(), head.into()),
            // One from an earlier time would be wrong.
            None => workspace.extra.shift_remove(HEAD),
        };
        true
    }

    /// Remembers which merged pull request has archived a workspace already. `false` if nothing is new.
    pub fn note_merge(&mut self, id: &str, url: &str) -> bool {
        let mut all = self.workspaces.iter_mut();
        let Some(workspace) = all.find(|one| one.workspace_id == id) else {
            return false;
        };
        let noted = &mut workspace.auto_archived_change_request_url;
        noted.replace(url.into()).as_deref() != Some(url)
    }

    /// Archives the workspaces whose folders somebody deleted, and returns their ids. If the folder of the
    /// project is gone too, the whole disk may be away, so they stay. For a workspace without a project,
    /// `place` is the folder that has to be there instead.
    pub fn archive_missing(
        &mut self,
        now: &str,
        is_gone: impl Fn(&str) -> bool,
        is_there: impl Fn(&str) -> bool,
        place: impl Fn(&Workspace) -> Option<String>,
    ) -> Vec<String> {
        let gone = self.workspaces.iter().filter(|one| {
            self.is_active(one)
                && is_gone(&one.cwd)
                && match &one.project_id {
                    Some(id) => self.project(id).is_some_and(|it| is_there(&it.root_path)),
                    None => place(one).is_some_and(|place| is_there(&place)),
                }
        });
        let mut gone: Vec<String> = gone.map(|one| one.workspace_id.clone()).collect();
        gone.retain(|id| self.archive(id, now, None));
        gone
    }

    /// Changes what the user chose for a project. `false` if there is no such project.
    pub fn change_project(
        &mut self,
        id: &str,
        now: &str,
        change: impl FnOnce(&mut Project),
    ) -> bool {
        let mut projects = self.projects.iter_mut();
        let Some(project) = projects.find(|project| project.project_id == id) else {
            return false;
        };
        change(project);
        project.updated_at = now.into();
        true
    }

    /// Forgets a project. The records of its workspaces stay.
    pub fn remove_project(&mut self, id: &str) {
        self.projects.retain(|project| project.project_id != id);
    }

    /// The workspace of a path: one of exactly this folder, or else the closest active one around it. The user's
    /// `home` is around too much to count.
    pub fn for_path(&self, path: &str, home: &str) -> Option<&Workspace> {
        let all = || self.workspaces.iter();
        let mut here = all().filter(|one| one.cwd == path);
        let active = all().find(|one| one.cwd == path && one.archived_at.is_none());
        let around = || {
            let around = all().filter(|one| {
                one.archived_at.is_none()
                    && one.cwd != home
                    && Path::new(path).starts_with(&one.cwd)
            });
            around.rev().max_by_key(|one| one.cwd.len())
        };
        active.or_else(|| here.next()).or_else(around)
    }

    /// Workspaces to show, the newest first.
    pub fn listed(&self, background: bool) -> Vec<&Workspace> {
        let mut found: Vec<_> = self
            .workspaces
            .iter()
            .filter(|workspace| self.is_active(workspace))
            .filter(|workspace| background || !workspace.background)
            .collect();
        found.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| a.workspace_id.cmp(&b.workspace_id))
        });
        found
    }

    /// Opens a folder: finds its workspace, brings an archived one back, or makes a new one.
    /// Returns the workspace's id.
    pub fn open(&mut self, folder: &Folder, around: &Surroundings) -> String {
        if let Some(index) = self.workspace_at(folder) {
            // It keeps its project, which can be a folder above it.
            if let Some(project) = self.workspaces[index].project_id.as_ref()
                && let Some(project) = self
                    .projects
                    .iter()
                    .position(|one| one.project_id == *project)
            {
                self.follow_project(project, folder, around);
            }
            let workspace = &mut self.workspaces[index];
            workspace.follow(folder.checkout, around.now);
            if workspace.archived_at.is_some() {
                self.hear_of_source(index, folder.checkout);
            }
            let workspace = &mut self.workspaces[index];
            if workspace.archived_at.take().is_some() {
                workspace.updated_at = around.now.into();
            }
            return workspace.workspace_id.clone();
        }
        let project_id = self.project_at(folder, around);
        self.add(folder, project_id, around, Wishes::default())
    }

    /// Brings an archived workspace back, and its project. Returns since when it was away, or
    /// `None` if it is not archived or its project is gone.
    pub fn bring_back(
        &mut self,
        id: &str,
        folder: &Folder,
        around: &Surroundings,
    ) -> Option<String> {
        let mut workspaces = self.workspaces.iter();
        let place = workspaces.position(|one| one.workspace_id == id)?;
        let workspace = &mut self.workspaces[place];
        let mut projects = self.projects.iter();
        let project = match &workspace.project_id {
            Some(id) => Some(projects.position(|one| one.project_id == *id)?),
            None => None,
        };
        let since = workspace.archived_at.take()?;
        workspace.follow(folder.checkout, around.now);
        workspace.updated_at = around.now.into();
        self.hear_of_source(place, folder.checkout);
        if let Some(index) = project {
            self.follow_project(index, folder, around);
            let project = &mut self.projects[index];
            if project.archived_at.take().is_some() {
                project.updated_at = around.now.into();
            }
        }
        Some(since)
    }

    /// Makes a new workspace, also if the folder has one already. Returns its id.
    pub fn create(
        &mut self,
        folder: &Folder,
        around: &Surroundings,
        mut wishes: Wishes,
    ) -> Result<String, CreateError> {
        self.decide_background(&mut wishes)?;
        let project_id = match &wishes.project {
            Some(id) => Some(self.usable_project(id)?),
            None => self.project_at(folder, around),
        };
        Ok(self.add(folder, project_id, around, wishes))
    }

    /// Makes sure that a workspace can be in this project.
    fn usable_project(&self, id: &str) -> Result<String, CreateError> {
        match self.project(id) {
            None => Err(CreateError::UnknownProject(id.into())),
            Some(project) if project.archived_at.is_some() => {
                Err(CreateError::ArchivedProject(id.into()))
            }
            Some(_) => Ok(id.into()),
        }
    }

    /// The same, but in the project of the workspace that the folder has already.
    pub fn create_beside(
        &mut self,
        folder: &Folder,
        around: &Surroundings,
        mut wishes: Wishes,
    ) -> Result<String, CreateError> {
        let known = self.workspace_at(folder);
        wishes.project = known.and_then(|index| self.workspaces[index].project_id.clone());
        self.create(folder, around, wishes)
    }

    /// A workspace that an agent asks for is hidden if the agent's own is, without another choice.
    fn decide_background(&self, wishes: &mut Wishes) -> Result<(), CreateError> {
        let Some(parent) = &wishes.parent else {
            return Ok(());
        };
        if wishes.id.as_ref() == Some(parent) {
            return Err(CreateError::OwnParent);
        }
        let mut known = self.workspaces.iter();
        let found = known.find(|one| one.workspace_id == *parent);
        let found = found.ok_or_else(|| CreateError::NoParent(parent.clone()))?;
        wishes.background.get_or_insert(found.background);
        Ok(())
    }

    /// Makes a workspace without a project, at a folder that was made for it. Returns its id.
    pub fn create_managed(
        &mut self,
        folder: &Folder,
        around: &Surroundings,
        mut wishes: Wishes,
    ) -> Result<String, CreateError> {
        self.decide_background(&mut wishes)?;
        Ok(self.add(folder, None, around, wishes))
    }

    fn add(
        &mut self,
        folder: &Folder,
        project_id: Option<String>,
        around: &Surroundings,
        wishes: Wishes,
    ) -> String {
        let placement = Placement::of(folder.path, folder.checkout);
        let new_id = || format!("wks_{}", (around.random_id)());
        let is_made = project_id.is_none() && folder.managed == Managed::Made;
        let base_branch = match folder.checkout {
            Checkout::Git { ours, .. } => ours.as_ref().and_then(|ours| ours.base.clone()),
            Checkout::None => None,
        };
        let source = match is_made {
            true => None,
            false => self.source_at(folder.path, folder.checkout).flatten(),
        };
        let name = match placement.branch.clone() {
            Some(branch) => branch,
            None if is_made && *folder.checkout == Checkout::None => "New workspace".into(),
            None => last_part(folder.path),
        };
        let mut workspace = Workspace {
            parent_workspace_id: wishes.parent,
            workspace_id: wishes.id.unwrap_or_else(new_id),
            project_id,
            cwd: folder.path.into(),
            kind: placement.kind,
            display_name: name,
            title: wishes.title,
            branch: placement.branch,
            worktree_root: placement.worktree_root,
            base_branch,
            is_paseo_owned_worktree: placement.is_ours,
            is_paseo_owned_directory: is_made,
            main_repo_root: placement.main_repo_root,
            created_at: around.now.into(),
            updated_at: around.now.into(),
            archived_at: None,
            auto_archived_change_request_url: None,
            pinned_at: None,
            metadata: wishes.metadata,
            labels: vec![],
            background: wishes.background == Some(true),
            extra: Map::new(),
        };
        if let Some(source) = source {
            workspace.distrust(&source);
        }
        let id = workspace.workspace_id.clone();
        self.workspaces.push(workspace);
        id
    }

    /// The oldest workspace at a folder, an active one before an archived one. An archived one
    /// does not count if its project is archived too. A link to a folder is another folder, as in
    /// Paseo.
    fn workspace_at(&self, folder: &Folder) -> Option<usize> {
        let mut here: Vec<_> = (0..self.workspaces.len())
            .filter(|&index| {
                let workspace = &self.workspaces[index];
                !workspace.background && workspace.cwd == folder.path
            })
            .collect();
        here.sort_by_key(|&index| {
            let workspace = &self.workspaces[index];
            (
                workspace.archived_at.is_some(),
                &workspace.created_at,
                &workspace.workspace_id,
            )
        });
        let first = *here.first()?;
        let workspace = &self.workspaces[first];
        let project = workspace.project_id.as_deref();
        let usable = workspace.archived_at.is_none()
            || project.is_none_or(|id| self.project(id).is_some_and(|p| p.archived_at.is_none()));
        usable.then_some(first)
    }

    /// The oldest active project of exactly this folder, or a new one. A folder that belongs to
    /// Paseo has none.
    pub fn project_at(&mut self, folder: &Folder, around: &Surroundings) -> Option<String> {
        if folder.managed != Managed::Outside {
            return None;
        }
        let projects = self.projects.iter().enumerate();
        let at = projects
            .filter(|(_, one)| one.archived_at.is_none() && one.root_path == folder.path)
            .min_by_key(|(_, one)| (&one.created_at, &one.project_id))
            .map(|(index, _)| index);
        let kind = match folder.checkout {
            Checkout::None => ProjectKind::NonGit,
            Checkout::Git { .. } => ProjectKind::Git,
        };
        let key = project_key(folder.real_path, folder.checkout, around.server_id);
        let Some(index) = at else {
            let id = format!("prj_{}", (around.random_id)());
            self.projects.push(Project {
                project_id: id.clone(),
                root_path: folder.path.into(),
                kind,
                display_name: last_part(folder.path),
                project_key: Some(key),
                custom_name: None,
                custom_icon_revision: None,
                created_at: around.now.into(),
                updated_at: around.now.into(),
                archived_at: None,
                extra: Map::new(),
            });
            return Some(id);
        };
        self.follow_project(index, folder, around);
        Some(self.projects[index].project_id.clone())
    }

    /// Takes over what Git says about a folder, for every active project and workspace that is
    /// exactly there.
    pub fn take_over(&mut self, folder: &Folder, around: &Surroundings) {
        for index in 0..self.projects.len() {
            if self.projects[index].archived_at.is_none() {
                self.follow_project(index, folder, around);
            }
        }
        for workspace in &mut self.workspaces {
            if workspace.archived_at.is_none() && workspace.cwd == folder.path {
                workspace.follow(folder.checkout, around.now);
            }
        }
    }

    /// Takes over what Git says about a project, if the project is at this folder.
    fn follow_project(&mut self, index: usize, folder: &Folder, around: &Surroundings) {
        let kind = match folder.checkout {
            Checkout::None => ProjectKind::NonGit,
            Checkout::Git { .. } => ProjectKind::Git,
        };
        let key = project_key(folder.real_path, folder.checkout, around.server_id);
        let here = self.projects[index].root_path == folder.path;
        let project = &mut self.projects[index];
        // What Git says here is only about the project if the project is here.
        if here && (project.kind != kind || project.project_key.as_ref() != Some(&key)) {
            project.kind = kind;
            project.project_key = Some(key);
            project.updated_at = around.now.into();
        }
    }
}

fn last_part(path: &str) -> String {
    path.rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(path)
        .into()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn git(branch: &str) -> Checkout {
        Checkout::Git {
            root: "/code/repo".into(),
            branch: Some(branch.into()),
            remote: None,
            main_root: None,
            ours: None,
        }
    }

    /// Opens a folder at a minute of the hour. `/link` leads to `/code/repo`.
    fn open(known: &mut Workspaces, path: &str, checkout: &Checkout, minute: u32) -> Workspace {
        let next = Cell::new(minute * 100);
        let id = known.open(
            &Folder {
                path,
                real_path: &path.replace("/link", "/code/repo"),
                checkout,
                managed: Managed::Outside,
            },
            &Surroundings {
                server_id: "srv",
                now: &format!("2026-01-01T00:{minute:02}:00.000Z"),
                random_id: &|| format!("{:016x}", next.replace(next.get() + 1)),
            },
        );
        known
            .workspaces
            .iter()
            .find(|workspace| workspace.workspace_id == id)
            .unwrap()
            .clone()
    }

    #[test]
    fn opening_a_folder_twice_gives_the_same_workspace() {
        let mut known = Workspaces::default();
        let first = open(&mut known, "/code/repo", &git("main"), 1);
        assert_eq!(
            (first.name(), first.kind),
            ("main", WorkspaceKind::LocalCheckout)
        );
        assert_eq!(known.projects[0].name(), "repo");
        assert_eq!(
            known.projects[0].project_key.as_deref(),
            Some("host:srv:/code/repo")
        );
        assert_eq!(open(&mut known, "/code/repo", &git("main"), 2), first);
        assert_eq!((known.projects.len(), known.workspaces.len()), (1, 1));
    }

    #[test]
    fn a_workspace_goes_with_its_folder_but_not_with_its_disk() {
        let mut known = Workspaces::default();
        let project = open(&mut known, "/code/repo", &git("main"), 1).project_id;
        for (id, folder, project_id) in [
            ("below", "/trees/a", project.clone()),
            ("there", "/trees/b", project),
            ("alone", "/top/workspaces/c", None),
            ("unknown", "/elsewhere", None),
        ] {
            let one = known.workspaces[0].clone();
            known.workspaces.push(Workspace {
                workspace_id: id.into(),
                cwd: folder.into(),
                project_id,
                ..one
            });
        }
        let mut archive = |there: &[&str]| {
            known.archive_missing(
                "later",
                |folder| folder != "/trees/b",
                |folder| there.contains(&folder),
                |one| one.cwd.starts_with("/top/").then(|| "/top".into()),
            )
        };
        assert_eq!(archive(&["/trees"]), Vec::<String>::new());
        assert_eq!(archive(&["/top"]), ["alone"]);
        let first = archive(&["/code/repo", "/top"]);
        assert_eq!((first.len(), first[1].as_str()), (2, "below"));
        assert_eq!(archive(&["/code/repo", "/top"]), Vec::<String>::new());
        let left = known.listed(true).into_iter();
        let left: Vec<_> = left.map(|one| one.workspace_id.as_str()).collect();
        assert_eq!(left, ["there", "unknown"]);
    }

    #[test]
    fn a_link_to_a_folder_has_a_workspace_and_a_project_of_its_own() {
        for [one, other] in [["/code/repo", "/link"], ["/link", "/code/repo"]] {
            let mut known = Workspaces::default();
            let first = open(&mut known, one, &git("main"), 1);
            let second = open(&mut known, other, &git("main"), 2);
            assert_eq!((&*first.cwd, &*second.cwd), (one, other));
            assert_ne!(first.workspace_id, second.workspace_id);
            assert_ne!(first.project_id, second.project_id);
            // The key tells that it is the same repository.
            let [first_key, second_key] = [0, 1].map(|n| known.projects[n].project_key.clone());
            assert_eq!(first_key.as_deref(), Some("host:srv:/code/repo"));
            assert_eq!(first_key, second_key);
            assert_eq!(open(&mut known, one, &git("main"), 3), first);
            assert_eq!(open(&mut known, other, &git("main"), 4), second);
            assert_eq!((known.projects.len(), known.workspaces.len()), (2, 2));
        }
    }

    #[test]
    fn a_new_workspace_gets_the_project_of_exactly_its_folder() {
        let mut known = Workspaces::default();
        let top = open(&mut known, "/code/repo", &git("main"), 1);
        let folder = Folder {
            path: "/code/repo/sub",
            real_path: "/code/repo/sub",
            checkout: &git("main"),
            managed: Managed::Outside,
        };
        let next = Cell::new(0);
        let around = Surroundings {
            server_id: "srv",
            now: "2026-01-01T00:02:00.000Z",
            random_id: &|| next.replace(next.get() + 1).to_string(),
        };
        let wishes = || Wishes {
            project: top.project_id.clone(),
            ..Wishes::default()
        };
        let below = known.create(&folder, &around, wishes()).unwrap();
        let project = |known: &Workspaces, id: &str| {
            let mut all = known.workspaces.iter();
            all.find(|one| one.workspace_id == id)
                .unwrap()
                .project_id
                .clone()
        };
        let beside = known.create_beside(&folder, &around, Wishes::default());
        assert_eq!(project(&known, &beside.unwrap()), top.project_id);
        assert_eq!(known.open(&folder, &around), below);
        assert_eq!(known.projects.len(), 1);

        let new = known.create(&folder, &around, Wishes::default()).unwrap();
        assert_ne!(project(&known, &new), top.project_id);
        assert_eq!(known.projects[1].root_path, folder.path);
    }

    #[test]
    fn a_folder_can_have_a_second_workspace_in_the_same_project() {
        let mut known = Workspaces::default();
        let first = open(&mut known, "/code/repo", &git("main"), 1);
        let folder = Folder {
            path: "/code/repo",
            real_path: "/code/repo",
            checkout: &git("main"),
            managed: Managed::Outside,
        };
        let around = Surroundings {
            server_id: "srv",
            now: "2026-01-01T00:02:00.000Z",
            random_id: &|| "new".into(),
        };
        let wishes = |project: Option<&str>| Wishes {
            title: Some("Second".into()),
            project: project.map(str::to_owned),
            ..Wishes::default()
        };
        let id = known.create(&folder, &around, wishes(None)).unwrap();
        assert_eq!((id.as_str(), known.projects.len()), ("wks_new", 1));
        let second = known.workspaces.last().unwrap();
        assert_eq!(second.project_id, first.project_id);
        assert_eq!(second.name(), "Second");
        let unknown = known.create(&folder, &around, wishes(Some("prj_x")));
        assert_eq!(unknown, Err(CreateError::UnknownProject("prj_x".into())));
        assert_eq!(known.workspaces.len(), 2);
    }

    #[test]
    fn a_folder_that_becomes_a_repository_keeps_its_workspace_and_project() {
        let mut known = Workspaces::default();
        let before = open(&mut known, "/code/repo", &Checkout::None, 1);
        let other = open(&mut known, "/code/other", &Checkout::None, 2);
        let take_over = |known: &mut Workspaces, checkout: &Checkout, now: &str| {
            let folder = Folder {
                path: "/code/repo",
                real_path: "/code/repo",
                checkout,
                managed: Managed::Outside,
            };
            let around = Surroundings {
                server_id: "srv",
                now,
                random_id: &|| unreachable!("nothing is new"),
            };
            known.take_over(&folder, &around);
        };
        take_over(&mut known, &git("main"), "later");
        let project = known
            .project(before.project_id.as_deref().unwrap())
            .unwrap();
        assert_eq!(
            (project.kind, &*project.updated_at),
            (ProjectKind::Git, "later")
        );
        let after = &known.workspaces[0];
        assert_eq!(after.workspace_id, before.workspace_id);
        assert_eq!(after.kind, WorkspaceKind::LocalCheckout);
        assert_eq!(after.branch.as_deref(), Some("main"));
        assert_eq!(known.workspaces[1], other);

        let same = known.clone();
        take_over(&mut known, &git("main"), "much later");
        assert_eq!(known, same);
        take_over(&mut known, &Checkout::None, "at last");
        assert_eq!(known.workspaces[0].kind, WorkspaceKind::Directory);
    }

    #[test]
    fn an_archived_workspace_leaves_its_project_empty_until_it_is_opened_again() {
        let mut known = Workspaces::default();
        let top = open(&mut known, "/code/repo", &git("main"), 1);
        let project = top.project_id.clone().unwrap();
        let deep = Workspace {
            workspace_id: "wks_deep".into(),
            cwd: "/code/repo/a/b".into(),
            ..top.clone()
        };
        known.workspaces.push(deep);
        let ids: Vec<_> = known
            .of_project(&project)
            .iter()
            .map(|one| one.workspace_id.clone())
            .collect();
        assert_eq!(ids, ["wks_deep".to_owned(), top.workspace_id.clone()]);
        assert!(known.empty_projects(true).is_empty());

        let now = "2026-01-01T00:02:00.000Z";
        assert!(ids.iter().all(|id| known.archive(id, now, None)));
        assert!(!known.archive(&ids[0], now, None) && !known.archive("wks_x", now, None));
        assert!(known.listed(true).is_empty() && known.of_project(&project).is_empty());
        assert_eq!(known.empty_projects(true)[0].project_id, project);

        let again = open(&mut known, "/code/repo", &git("main"), 3);
        assert_eq!(again.workspace_id, top.workspace_id);
        assert!(known.empty_projects(true).is_empty());
        known.remove_project(&project);
        assert!(known.projects.is_empty() && !known.is_active(&again));
    }

    #[test]
    fn a_workspace_follows_git_but_keeps_its_first_name() {
        let mut known = Workspaces::default();
        open(&mut known, "/code/repo", &git("main"), 1);
        let moved = open(&mut known, "/code/repo", &git("other"), 2);
        assert_eq!(
            (moved.name(), moved.branch.as_deref()),
            ("main", Some("other"))
        );
        assert_eq!(moved.updated_at, "2026-01-01T00:02:00.000Z");
        let plain = open(&mut known, "/code/repo", &Checkout::None, 3);
        assert_eq!((plain.kind, plain.branch), (WorkspaceKind::Directory, None));
        assert_eq!(known.projects[0].kind, ProjectKind::NonGit);
    }

    #[test]
    fn an_archived_workspace_comes_back_unless_its_project_is_archived() {
        let mut known = Workspaces::default();
        let first = open(&mut known, "/code/plain", &Checkout::None, 1);
        known.workspaces[0].archived_at = Some("2026-01-01T00:02:00.000Z".into());
        assert!(known.listed(false).is_empty());
        let back = open(&mut known, "/code/plain", &Checkout::None, 3);
        assert_eq!(
            (&back.workspace_id, &back.archived_at),
            (&first.workspace_id, &None)
        );

        known.workspaces[0].archived_at = Some("2026-01-01T00:04:00.000Z".into());
        known.projects[0].archived_at = Some("2026-01-01T00:04:00.000Z".into());
        let new = open(&mut known, "/code/plain", &Checkout::None, 5);
        assert_ne!(new.workspace_id, first.workspace_id);
        assert_eq!(known.projects.len(), 2);
    }

    #[test]
    fn a_workspace_can_come_back_with_its_project() {
        let mut known = Workspaces::default();
        let id = open(&mut known, "/code/plain", &Checkout::None, 1).workspace_id;
        let since = "2026-01-01T00:02:00.000Z";
        known.workspaces[0].archived_at = Some(since.into());
        known.projects[0].archived_at = Some(since.into());
        let mut bring_back = |id: &str| {
            let folder = Folder {
                path: "/code/plain",
                real_path: "/code/plain",
                checkout: &Checkout::None,
                managed: Managed::Outside,
            };
            let around = Surroundings {
                server_id: "srv",
                now: "2026-01-01T00:03:00.000Z",
                random_id: &|| "x".into(),
            };
            known.bring_back(id, &folder, &around)
        };
        assert_eq!(bring_back("wks_other"), None);
        assert_eq!(bring_back(&id).as_deref(), Some(since));
        assert_eq!(bring_back(&id), None);
        assert_eq!(known.listed(false).len(), 1);
        assert_eq!(known.projects[0].archived_at, None);
    }

    #[test]
    fn lists_the_newest_first_and_hides_background_ones() {
        let mut known = Workspaces::default();
        for (minute, path) in ["/a", "/b", "/c"].into_iter().enumerate() {
            open(&mut known, path, &Checkout::None, minute as u32);
        }
        known.workspaces[1].background = true;
        let names = |background| -> Vec<String> {
            known
                .listed(background)
                .iter()
                .map(|workspace| workspace.name().into())
                .collect()
        };
        assert_eq!(names(false), ["c", "a"]);
        assert_eq!(names(true), ["c", "b", "a"]);
    }

    #[test]
    fn saved_records_keep_fields_this_version_does_not_know() {
        let saved = serde_json::json!({
            "workspaceId": "wks_1", "projectId": null, "cwd": "/a", "kind": "directory",
            "displayName": "a", "createdAt": "t", "updatedAt": "t", "archivedAt": null,
            "labels": ["x"], "newThing": 1,
        });
        let workspace: Workspace = serde_json::from_value(saved).unwrap();
        let again = serde_json::to_value(workspace).unwrap();
        assert_eq!(
            (&again["labels"][0], &again["newThing"]),
            (&"x".into(), &1.into())
        );
        assert_eq!(again["metadata"], serde_json::json!({}));
    }
}
