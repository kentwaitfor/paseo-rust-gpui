//! Workspaces that get a new worktree of their own.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use paseo_core::git::{Note, Wanted};
use paseo_core::workspaces::{Managed, NewWorktree, Wishes, Workspace, WorkspaceKind};
use serde_json::Value;
use tokio::sync::{Mutex, OwnedMutexGuard};

use super::managed::is_used;
use super::{Directory, Entry, Looker, OpenError, real_path};
use crate::adapters::files::certain_path;
use crate::adapters::git::{self, Again, Made, NotMade, NotRemoved, Place, Tip};
use crate::updates::Update;

/// What a new worktree is made from.
#[derive(Debug)]
pub struct Source {
    /// A folder in the repository. Without one, the project says where that is.
    pub folder: Option<String>,
    /// For the new folder.
    pub name: Option<String>,
    pub wanted: Wanted,
}

/// Who works on a folder now, so that nobody makes a worktree while somebody else deletes it.
#[derive(Default)]
pub(super) struct Turns(StdMutex<HashMap<PathBuf, Arc<Mutex<()>>>>);

/// A worktree that goes with its workspaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Own {
    pub root: String,
    /// The first folder of its repository.
    pub repository: String,
}

/// The worktree of a workspace, if it goes with it. As in Paseo, one that somebody made by hand goes too if it is
/// where Paseo keeps its worktrees, or if it has Paseo's note (issue 316).
pub fn own(workspace: &Workspace) -> Option<Own> {
    let (Some(root), Some(repository)) = (&workspace.worktree_root, &workspace.main_repo_root)
    else {
        return None;
    };
    workspace.is_paseo_owned_worktree.then(|| Own {
        root: root.clone(),
        repository: repository.clone(),
    })
}

/// Writes the branches of these workspaces into notes that do not have one yet, because older versions of Paseo
/// left it out. It is the branch that clients saw last, and not what Git says now.
pub(super) fn note_branches<'a>(workspaces: impl IntoIterator<Item = &'a Workspace>) {
    for workspace in workspaces {
        let (Some(root), Some(branch)) = (&workspace.worktree_root, &workspace.branch) else {
            continue;
        };
        if !workspace.is_paseo_owned_worktree {
            continue;
        }
        if let Err(error) = git::change_note(root, |note| note.with_branch(branch)) {
            let id = &workspace.workspace_id;
            tracing::warn!(id, %error, "cannot note the branch of a worktree");
        }
    }
}

/// Why a workspace is not compared with something else.
#[derive(Debug, thiserror::Error)]
pub enum NotChanged {
    #[error("Workspace is unavailable")]
    NoWorkspace,
    #[error("Workspace is not a Git checkout")]
    NoRepository,
    #[error("Workspace is not a Paseo worktree")]
    NotOurs,
    #[error("{0}")]
    Unreadable(String),
    #[error(transparent)]
    Base(#[from] NotMade),
    #[error(transparent)]
    Save(#[from] io::Error),
}

/// Why the user could not allow the code of a workspace to run.
#[derive(Debug, thiserror::Error)]
pub enum NotTrusted {
    #[error("Workspace not found: {0}")]
    NoWorkspace(String),
    #[error(transparent)]
    Note(#[from] git::UnreadNote),
    #[error(transparent)]
    Save(#[from] io::Error),
}

impl Directory {
    /// Waits until nobody else archives or brings back a workspace in the same worktree.
    pub async fn turn(&self, workspace: &Workspace) -> OwnedMutexGuard<()> {
        let root = workspace.worktree_root.as_ref().unwrap_or(&workspace.cwd);
        self.turn_at(root).await
    }

    pub async fn turn_at(&self, root: &str) -> OwnedMutexGuard<()> {
        // Workspaces can know the same folder by different paths, and it can be gone meanwhile.
        let root = Path::new(root);
        let root = certain_path(root).unwrap_or_else(|| root.to_owned());
        let turn = {
            // Every change is a single step, so the map is whole after a panic.
            let turns = self.turns.0.lock();
            let mut turns = turns.unwrap_or_else(PoisonError::into_inner);
            turns.retain(|_, turn| Arc::strong_count(turn) > 1);
            Arc::clone(turns.entry(root).or_default())
        };
        turn.lock_owned().await
    }

    /// The worktree at this path or around it, if it is one of ours. As in Paseo, every folder at the place of a
    /// worktree counts, also one that somebody else put there. Elsewhere, a worktree needs our note and has to be
    /// known to Git.
    pub async fn own_at(&self, path: &str) -> Option<Own> {
        let path = self.absolute(path);
        // A link leads to a folder that has to be ours by itself.
        let real = real_path(&path);
        if self.is_apart(&path) || self.is_apart(&real) {
            return None;
        }
        let place = self.place_of_worktree(&real);
        let made = self.made_worktrees(&real).await.unwrap_or_default();
        let made = made.into_iter().map(|made| made.worktree.path);
        let mut around: Vec<_> = made
            .filter(|root| Path::new(&real).starts_with(root))
            .filter(|root| match &place {
                Some(place) => root != place && Path::new(root).starts_with(place),
                None => true,
            })
            .collect();
        around.sort_by_key(|root| std::cmp::Reverse(root.len()));
        let noted = around
            .into_iter()
            .find(|root| git::noted(root).is_ok_and(|noted| noted.is_some()));
        let root = noted.or(place)?;
        let repository = match git::main_checkout(&root).await {
            Some(repository) => repository,
            None => self.recorded_repository(&root).await,
        };
        Some(Own { root, repository })
    }

    /// The folder of the worktree in which `real` is, going only by where Paseo puts worktrees.
    fn place_of_worktree(&self, real: &str) -> Option<String> {
        let all = real_path(&self.worktrees.to_string_lossy());
        let mut below = Path::new(real).strip_prefix(&all).ok()?.components();
        let place = Path::new(&all).join(below.next()?).join(below.next()?);
        Some(place.to_string_lossy().into_owned())
    }

    /// The repository of a worktree that Git cannot read any more. If nobody wrote it down, it is the folder above,
    /// where Git finds nothing to do.
    async fn recorded_repository(&self, root: &str) -> String {
        let known = self.known.lock().await;
        let mut owned = known.workspaces.iter().filter_map(own);
        let found = owned.find(|own| own.root == root).map(|own| own.repository);
        let above = || {
            Path::new(root)
                .parent()
                .map(|above| above.to_string_lossy().into_owned())
        };
        found.or_else(above).unwrap_or_default()
    }

    /// The active workspaces in a worktree.
    pub async fn in_worktree(&self, own: &Own) -> Vec<Workspace> {
        let known = self.known.lock().await;
        let here = known.workspaces.iter().filter(|one| {
            let folder = one.worktree_root.as_ref().unwrap_or(&one.cwd);
            one.archived_at.is_none() && real_path(folder) == own.root
        });
        here.cloned().collect()
    }

    /// The workspace that somebody means with a path.
    pub async fn at_path(&self, path: &str) -> Option<String> {
        let path = self.absolute(path);
        let real = real_path(&path);
        let known = self.known.lock().await;
        let mut active = known.workspaces.iter();
        let worktree = active.find(|one| {
            one.archived_at.is_none()
                && one.kind == WorkspaceKind::Worktree
                && real_path(&one.cwd) == real
        });
        let found = worktree.or_else(|| known.for_path(&path, &self.user_home.to_string_lossy()));
        found.map(|found| found.workspace_id.clone())
    }

    /// Whether an active workspace needs this folder, apart from those that are `leaving`.
    pub async fn needs(&self, root: &str, leaving: &[String]) -> bool {
        is_used(&*self.known.lock().await, Path::new(root), leaving)
    }

    /// Deletes a worktree. Without `force`, it stays if anything in it is not committed.
    pub async fn delete_worktree(&self, own: &Own, force: bool) -> Result<(), NotRemoved> {
        git::remove(&own.repository, &own.root, force).await?;
        self.look(&own.repository, Looker::Daemon);
        Ok(())
    }

    /// Makes the worktree of an archived workspace again. `source` is the first folder of its repository.
    pub async fn make_again(&self, workspace: &Workspace, source: &str) -> Result<(), NotMade> {
        let named = |branch: &str| Tip::Branch(branch.to_owned());
        let tip = match workspace.head() {
            Some(head) => Some(match head.strip_prefix("refs/heads/") {
                Some(branch) => named(branch),
                None => Tip::Commit(head.to_owned()),
            }),
            None => workspace.branch.as_deref().map(named),
        };
        let gone = Again {
            repository: source,
            root: workspace.worktree_root.as_deref(),
            cwd: &workspace.cwd,
            tip: tip.as_ref(),
            base: workspace.base_branch.as_deref(),
            untrusted: untrusted(workspace),
        };
        git::make_again(gone, &self.worktrees).await
    }

    /// Whether nothing of a worktree's own may run, because its files are from somebody that the user does not
    /// trust.
    pub async fn is_untrusted(&self, root: &str) -> bool {
        let note = git::note_of(root).await.unwrap_or_default();
        if !note["untrustedSource"].is_null() {
            return true;
        }
        let known = self.known.lock().await;
        let mut here = known.workspaces.iter().filter(|one| {
            let folder = one.worktree_root.as_ref().unwrap_or(&one.cwd);
            real_path(folder) == real_path(root)
        });
        here.any(|one| untrusted(one).is_some())
    }

    /// Keeps new worktrees in another folder.
    pub fn with_worktrees(mut self, folder: Option<PathBuf>) -> Self {
        self.worktrees = folder.unwrap_or(self.worktrees);
        self
    }

    /// The folder that all new worktrees are in.
    pub fn all_worktrees(&self) -> &Path {
        &self.worktrees
    }

    /// Makes a worktree, and a workspace in it.
    pub async fn create_in_worktree(
        &self,
        source: Source,
        wishes: Wishes,
    ) -> Result<Entry, OpenError> {
        let project = wishes.project.as_deref();
        let folder = self.source_folder(source.folder, project).await?;
        let name = source.name.as_deref();
        let made = match self.is_apart(&folder) {
            true => return Err(NotMade::NoRepository.into()),
            false => git::make(&folder, name, source.wanted, &self.worktrees).await?,
        };
        let entry = self.move_in(&folder, &made, wishes).await;
        let Err(error) = entry else {
            return entry;
        };
        // Nobody could find it again.
        Err(match git::undo(&made).await {
            Ok(()) => error,
            Err(also) => OpenError::NotUndone(format!("{error}; rollback also failed: {also}")),
        })
    }

    /// The worktrees that Paseo made for a repository.
    pub async fn made_worktrees(&self, folder: &str) -> Result<Vec<Place>, NotMade> {
        let folder = self.absolute(folder);
        match self.is_apart(&folder) {
            true => Err(NotMade::NoRepository),
            false => git::made_worktrees(&folder, &self.worktrees).await,
        }
    }

    /// Compares the worktree of a workspace with `asked` from now on. Returns the full name of the new base.
    pub async fn set_base(&self, id: &str, asked: &str, at: &str) -> Result<String, NotChanged> {
        let found = self.find(id).await.map(|entry| entry.workspace);
        let active = found.filter(|one| one.archived_at.is_none());
        let folder = active.map(|one| one.cwd);
        let state = self
            .repository(&folder.ok_or(NotChanged::NoWorkspace)?)
            .await;
        let state = state.map_err(|error| NotChanged::Unreadable(error.to_string()))?;
        let root = state.ok_or(NotChanged::NoRepository)?.root;
        if !git::is_made(&root, &self.worktrees) {
            return Err(NotChanged::NotOurs);
        }
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let is_active = |one: &Workspace| one.workspace_id == id && one.archived_at.is_none();
        if !next.workspaces.iter().any(is_active) {
            return Err(NotChanged::NoWorkspace);
        }
        let is_there = |one: &Workspace| {
            let there = one.worktree_root.as_ref().unwrap_or(&one.cwd);
            one.archived_at.is_none() && (one.workspace_id == id || *there == root)
        };
        let (before, base) = git::set_base(&root, asked).await?;
        let mut changed = vec![];
        for workspace in next.workspaces.iter_mut().filter(|one| is_there(one)) {
            workspace.base_branch = Some(base.clone());
            workspace.updated_at = at.to_owned();
            changed.push((workspace.workspace_id.clone(), workspace.cwd.clone()));
        }
        if let Err(error) = self.save(&mut known, next) {
            git::change_note(&root, |note| Some(note.with_base(&before)))
                .map_err(io::Error::other)?;
            return Err(error.into());
        }
        drop(known);
        for (id, folder) in changed {
            self.publish(Update::Workspace(id));
            self.read_again(&folder).await;
        }
        Ok(base)
    }

    /// The user allows the code in the folder of a workspace to run. Returns the workspace, or `None` if
    /// that was so before.
    pub async fn trust(&self, id: &str, at: &str) -> Result<Option<Workspace>, NotTrusted> {
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let there = |one: &Workspace| one.worktree_root.as_ref().unwrap_or(&one.cwd).clone();
        let mut workspaces = next.workspaces.iter();
        let found = workspaces.find(|one| one.workspace_id == id && one.archived_at.is_none());
        let found = found.ok_or_else(|| NotTrusted::NoWorkspace(id.into()))?;
        let root = there(found);
        // If this goes wrong, the user can try it again.
        let mut is_new = git::change_note(&root, Note::trusted)?;
        let real = real_path(&root);
        let mut changed = vec![];
        for workspace in &mut next.workspaces {
            let is_there = workspace.workspace_id == id || real_path(&there(workspace)) == real;
            if is_there && workspace.trust() {
                workspace.updated_at = at.to_owned();
                is_new = true;
                changed.push(workspace.workspace_id.clone());
            }
        }
        self.save(&mut known, next)?;
        let mut workspaces = known.workspaces.iter();
        let found = workspaces.find(|one| one.workspace_id == id).cloned();
        drop(known);
        for id in changed {
            self.publish(Update::Workspace(id));
        }
        Ok(found.filter(|_| is_new))
    }

    async fn move_in(&self, source: &str, made: &Made, wishes: Wishes) -> Result<Entry, OpenError> {
        let is_managed = self.managed(source, &real_path(source)) != Managed::Outside;
        self.change_at(made.repository.clone(), |known, repository, around| {
            let new = NewWorktree {
                source,
                is_managed,
                repository,
                root: &made.root,
                cwd: &made.cwd,
                branch: &made.branch,
                base: &made.base,
                untrusted: made.untrusted.clone(),
            };
            self.announced(wishes, |wishes| {
                known.create_in_worktree(&new, around, wishes)
            })
        })
        .await
    }

    /// The folder that a new worktree is made from.
    pub async fn source_folder(
        &self,
        folder: Option<String>,
        project: Option<&str>,
    ) -> Result<String, OpenError> {
        let folder = folder.filter(|folder| !folder.is_empty());
        match (folder, project.filter(|id| !id.is_empty())) {
            (Some(folder), _) => Ok(self.absolute(&folder)),
            (None, Some(id)) => self.root_of(id).await,
            (None, None) => Err(OpenError::NoSource),
        }
    }

    async fn root_of(&self, project: &str) -> Result<String, OpenError> {
        let known = self.known.lock().await;
        let found = known.project(project);
        let found = found.filter(|project| project.archived_at.is_none());
        let root = found.map(|project| project.root_path.clone());
        root.ok_or_else(|| OpenError::NoProject(project.to_owned()))
    }
}

/// Where a workspace's files came from, if the user does not trust them.
fn untrusted(workspace: &Workspace) -> Option<&Value> {
    let source = workspace.extra.get("untrustedSource");
    source.filter(|source| !source.is_null())
}

/// The name of a worktree's own folder.
pub fn folder_name(root: &str) -> Option<String> {
    let name = Path::new(root).file_name()?;
    Some(name.to_string_lossy().into_owned())
}
