//! Workspaces that get a new worktree of their own.

use std::path::{Path, PathBuf};

use paseo_core::git::Wanted;
use paseo_core::workspaces::{Managed, NewWorktree, Wishes};

use super::{Directory, Entry, OpenError, real_path};
use crate::adapters::git::{self, Made, NotMade, Place};

/// What a new worktree is made from.
#[derive(Debug)]
pub struct Source {
    /// A folder in the repository. Without one, the project says where that is.
    pub folder: Option<String>,
    /// For the new folder.
    pub name: Option<String>,
    pub wanted: Wanted,
}

impl Directory {
    /// Keeps new worktrees in another folder.
    pub fn with_worktrees(mut self, folder: Option<PathBuf>) -> Self {
        self.worktrees = folder.unwrap_or(self.worktrees);
        self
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
            };
            Ok(known.create_in_worktree(&new, around, wishes)?)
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

/// The name of a worktree's own folder.
pub fn folder_name(root: &str) -> Option<String> {
    let name = Path::new(root).file_name()?;
    Some(name.to_string_lossy().into_owned())
}
