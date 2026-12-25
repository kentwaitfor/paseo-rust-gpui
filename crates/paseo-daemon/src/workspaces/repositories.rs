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
    seen: StdMutex<HashMap<String, git::State>>,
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
        let Some(state) = git::state(&workspace.cwd).await else {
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

    pub(super) fn seen(&self) -> std::sync::MutexGuard<'_, HashMap<String, git::State>> {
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
        let mut within = Path::new(path)
            .ancestors()
            .take_while(|folder| !self.is_managed(folder));
        match self.managed(path, &real_path(path)) {
            Managed::Outside => git::checkout(path).await,
            _ if within.any(|folder| folder.join(".git").exists()) => git::checkout(path).await,
            _ => Checkout::None,
        }
    }
}
