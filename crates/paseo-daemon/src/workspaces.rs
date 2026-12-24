//! Opens and lists workspaces, and saves every change before it counts.

use std::io;
use std::path::{Component, Path, PathBuf};

use futures_util::future::join_all;
use paseo_core::workspaces::{Folder, Project, Surroundings, Workspace, WorkspaceKind, Workspaces};
use tokio::sync::Mutex;

use crate::adapters::git;
use crate::adapters::registry::Registry;

/// Git commands to run at the same time for a list.
const READS_AT_ONCE: usize = 8;

pub struct Directory {
    known: Mutex<Workspaces>,
    registry: Registry,
    server_id: String,
    user_home: PathBuf,
}

/// A workspace with its project, as they are now.
pub struct Entry {
    pub workspace: Workspace,
    pub project: Option<Project>,
    /// Only in lists, and only for repositories.
    pub git: Option<git::State>,
}

impl Entry {
    async fn read_git(&mut self) {
        if self.workspace.kind != WorkspaceKind::Directory {
            self.git = git::state(&self.workspace.cwd).await;
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("Directory not found: {0}")]
    NotFound(String),
    #[error("Failed to save the workspace: {0}")]
    Save(#[from] io::Error),
}

impl Directory {
    pub fn load(home: &Path, server_id: String, user_home: PathBuf) -> anyhow::Result<Self> {
        let registry = Registry::new(home);
        Ok(Self {
            known: Mutex::new(registry.load()?),
            registry,
            server_id,
            user_home,
        })
    }

    pub async fn open(&self, asked: &str) -> Result<Entry, OpenError> {
        let path = self.absolute(asked);
        let is_folder = tokio::fs::metadata(&path)
            .await
            .is_ok_and(|found| found.is_dir());
        if !is_folder {
            return Err(OpenError::NotFound(path));
        }
        let checkout = git::checkout(&path).await;
        let real = real_path(&path);
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let id = next.open(
            &Folder {
                path: &path,
                real_path: &real,
                checkout: &checkout,
            },
            &Surroundings {
                server_id: &self.server_id,
                now: &format!("{:.3}", jiff::Timestamp::now()),
                real_path: &real_path,
                random_id: &|| format!("{:016x}", rand::random::<u64>()),
            },
        );
        if next != *known {
            // The lock is held while saving, so that saves cannot overtake each other.
            tokio::task::block_in_place(|| self.registry.save(&next))?;
            *known = next;
        }
        let found = known
            .workspaces
            .iter()
            .find(|workspace| workspace.workspace_id == id);
        found
            .map(|workspace| entry(&known, workspace))
            .ok_or(OpenError::NotFound(path))
    }

    /// A workspace with its project, as they were last saved.
    pub async fn find(&self, id: &str) -> Option<Entry> {
        let known = self.known.lock().await;
        let found = known
            .workspaces
            .iter()
            .find(|workspace| workspace.workspace_id == id);
        found.map(|workspace| entry(&known, workspace))
    }

    /// Workspaces that pass `wanted`, the newest first, and how many passed.
    pub async fn list(
        &self,
        background: bool,
        limit: usize,
        wanted: impl Fn(&Workspace) -> bool,
    ) -> (Vec<Entry>, usize) {
        let (mut entries, total) = {
            let known = self.known.lock().await;
            let mut found = known.listed(background);
            found.retain(|workspace| wanted(workspace));
            let shown = found
                .iter()
                .take(limit)
                .map(|workspace| entry(&known, workspace));
            (shown.collect::<Vec<_>>(), found.len())
        };
        for some in entries.chunks_mut(READS_AT_ONCE) {
            let mut reads = Vec::new();
            for entry in some {
                reads.push(entry.read_git());
            }
            join_all(reads).await;
        }
        (entries, total)
    }

    /// Makes `~` and relative paths absolute, and takes out `.` and `..`.
    fn absolute(&self, asked: &str) -> String {
        let path = match asked.strip_prefix('~') {
            Some("") => self.user_home.clone(),
            Some(rest) if rest.starts_with('/') => {
                self.user_home.join(rest.trim_start_matches('/'))
            }
            _ => std::path::absolute(asked).unwrap_or_else(|_| asked.into()),
        };
        let mut plain = PathBuf::new();
        for part in path.components() {
            match part {
                Component::ParentDir => {
                    plain.pop();
                }
                Component::CurDir => {}
                part => plain.push(part),
            }
        }
        plain.to_string_lossy().into_owned()
    }
}

fn entry(known: &Workspaces, workspace: &Workspace) -> Entry {
    let project = workspace
        .project_id
        .as_deref()
        .and_then(|id| known.project(id));
    Entry {
        workspace: workspace.clone(),
        project: project.cloned(),
        git: None,
    }
}

fn real_path(path: &str) -> String {
    let real = std::fs::canonicalize(path);
    real.map_or_else(|_| path.into(), |real| real.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn an_opened_folder_is_still_known_after_a_restart() {
        let base = std::env::temp_dir().join(format!("paseo-directory-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("plain")).unwrap();
        let load = || Directory::load(&base.join("home"), "srv".into(), base.clone()).unwrap();
        let first = load().open("~/plain/../plain/").await.unwrap();
        assert!(
            first.workspace.cwd.ends_with("/plain"),
            "{}",
            first.workspace.cwd
        );
        let again = load();
        let (listed, total) = again.list(false, 10, |_| true).await;
        assert_eq!((total, &listed[0].workspace), (1, &first.workspace));
        assert_eq!(again.list(false, 0, |_| true).await.0.len(), 0);
        let missing = again.open("~/missing").await;
        assert!(matches!(missing, Err(OpenError::NotFound(path)) if path.ends_with("/missing")));
        std::fs::remove_dir_all(&base).unwrap();
    }
}
