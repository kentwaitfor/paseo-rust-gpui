//! What Git says about the folders of workspaces.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use futures_util::future::join_all;
use paseo_core::workspaces::{Checkout, Managed, Workspace, WorkspaceKind};

use super::{Directory, real_path};
use crate::adapters::git;
use crate::updates::{Update, Updates};

/// Repositories to read at the same time.
const READS_AT_ONCE: usize = 8;

/// What the repository of each workspace, by id, looked like when it was last read.
pub(super) struct Repositories {
    seen: StdMutex<HashMap<String, git::Report>>,
    pub(super) updates: Arc<Updates>,
}

impl Repositories {
    pub(super) fn new(updates: Arc<Updates>) -> Self {
        Self {
            seen: StdMutex::default(),
            updates,
        }
    }

    /// Reads a repository, and tells clients if it is not as before.
    pub(super) async fn read(&self, workspace: &Workspace) {
        if workspace.kind == WorkspaceKind::Directory {
            return;
        }
        let Ok(Some(state)) = git::report(&workspace.cwd).await else {
            return;
        };
        let before = self
            .seen()
            .insert(workspace.workspace_id.clone(), state.clone());
        if before.as_ref() != Some(&state) {
            let id = workspace.workspace_id.clone();
            self.updates.publish(Update::Workspace(id));
        }
    }

    pub(super) async fn read_all(&self, workspaces: &[Workspace]) {
        for some in workspaces.chunks(READS_AT_ONCE) {
            join_all(some.iter().map(|workspace| self.read(workspace))).await;
        }
    }

    pub(super) fn seen(&self) -> std::sync::MutexGuard<'_, HashMap<String, git::Report>> {
        // Every change is a single step, so the map is whole after a panic.
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Directory {
    /// Reads the repositories of workspaces that a client got. This happens afterwards, so that a
    /// list never waits for Git.
    pub fn look_at(&self, shown: Vec<Workspace>) {
        let repositories = Arc::clone(&self.repositories);
        tokio::spawn(async move { repositories.read_all(&shown).await });
    }

    /// What Git says about a folder. One that Paseo made is only in a repository of its own, not
    /// in one around the data folder.
    pub(super) async fn checkout(&self, path: &str) -> Checkout {
        match self.has_repository(path) {
            true => git::checkout(path).await,
            false => Checkout::None,
        }
    }

    /// Reads the repository of a folder again, after something was done to it. Clients hear of what is new.
    pub async fn read_again(&self, path: &str) {
        let path = self.absolute(path);
        let known = self.known.lock().await;
        let there = known.listed(true).into_iter();
        let there: Vec<Workspace> = there
            .filter(|workspace| workspace.cwd == path)
            .cloned()
            .collect();
        drop(known);
        self.repositories.read_all(&there).await;
    }

    /// The state of the repository around a folder. `None` if there is none.
    pub async fn repository(&self, path: &str) -> Result<Option<git::Report>, git::Unreadable> {
        match self.has_repository(path) {
            true => git::report(path).await,
            false => Ok(None),
        }
    }

    /// Whether Paseo made a folder and it has no repository of its own.
    pub fn is_apart(&self, path: &str) -> bool {
        !self.has_repository(path)
    }

    /// Whether Git may look for a repository around a folder.
    fn has_repository(&self, path: &str) -> bool {
        let mut within = Path::new(path)
            .ancestors()
            .take_while(|folder| !self.is_managed(folder));
        self.managed(path, &real_path(path)) == Managed::Outside
            || within.any(|folder| folder.join(".git").exists())
    }
}
