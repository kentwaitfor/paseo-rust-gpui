//! Folders that Paseo makes for workspaces without a project.

use std::io;
use std::path::{Path, PathBuf};

use paseo_core::workspaces::{Managed, Wishes, Workspace, Workspaces};

use super::{Directory, Entry, OpenError, real_path};
use crate::adapters::files::certain_path;

/// What became of a folder that was made for a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cleared {
    Gone,
    /// It is still there, for this reason.
    Left(String),
}

fn is_managed_id(id: &str) -> bool {
    let is_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    id.strip_prefix("wks_")
        .is_some_and(|id| id.len() == 16 && id.bytes().all(is_hex))
}

impl Directory {
    /// Makes a new workspace without a project, and a folder for it.
    pub async fn create_managed(&self, mut wishes: Wishes) -> Result<Entry, OpenError> {
        let id = wishes
            .id
            .take()
            .unwrap_or_else(|| (self.around().random_id)());
        let id = match id.strip_prefix("wks_") {
            Some(_) => id,
            None => format!("wks_{id}"),
        };
        if !is_managed_id(&id) {
            return Err(OpenError::BadId(id));
        }
        let path = self.managed.join(&id);
        let was_there = path.is_dir();
        tokio::fs::create_dir_all(&path).await?;
        wishes.id = Some(id);
        let text = path.to_string_lossy();
        let made = self.change(&text, |known, folder, around| {
            self.announced(wishes, |wishes| {
                known.create_managed(folder, around, wishes)
            })
        });
        let made = made.await;
        if made.is_err() && !was_there {
            // Only if it is still empty.
            let _ = tokio::fs::remove_dir(&path).await;
        }
        made
    }

    /// The folder that was made for this workspace. `None` if it is not certain that nobody else
    /// owns it, so that nothing deletes it.
    pub fn made_for(&self, workspace: &Workspace) -> Option<PathBuf> {
        let path = PathBuf::from(&workspace.cwd);
        let ours = workspace.is_paseo_owned_directory
            && path.parent().is_some_and(|parent| self.is_managed(parent))
            && path.file_name()?.to_str().is_some_and(is_managed_id);
        let real = match std::fs::symlink_metadata(&path) {
            // A link could lead anywhere.
            Ok(found) => found.is_dir(),
            Err(error) => error.kind() == io::ErrorKind::NotFound,
        };
        (ours && real).then_some(path)
    }

    /// Whether a workspace there would have no project, because Paseo made the folder.
    pub fn is_managed_there(&self, asked: &str) -> bool {
        let path = self.absolute(asked);
        self.managed(&path, &real_path(&path)) != Managed::Outside
    }

    pub(super) fn managed(&self, path: &str, real: &str) -> Managed {
        let root = real_path(&self.managed.to_string_lossy());
        let below = Path::new(path).strip_prefix(&self.managed);
        let below = below.or_else(|_| Path::new(real).strip_prefix(&root));
        match below.map_or(0, |below| below.components().count()) {
            0 => Managed::Outside,
            1 => Managed::Made,
            _ => Managed::Below,
        }
    }

    pub(super) fn is_managed(&self, folder: &Path) -> bool {
        folder == self.managed
            || real_path(&folder.to_string_lossy()) == real_path(&self.managed.to_string_lossy())
    }

    /// The folder that would go with a workspace, if `leaving` are all archived together.
    pub async fn goes_with(&self, workspace: &Workspace, leaving: &[String]) -> Option<PathBuf> {
        let path = self.made_for(workspace)?;
        let known = self.known.lock().await;
        (!is_used(&known, &path, leaving)).then_some(path)
    }

    /// Deletes the folder that was made for an archived workspace, unless another one uses it.
    /// `None` if nothing had to be deleted, or why the folder is still there. Without `also_full`,
    /// only an empty folder goes.
    pub async fn clear_away(&self, workspace: &Workspace, also_full: bool) -> Option<Cleared> {
        let path = self.made_for(workspace)?;
        // Held, so that nobody opens a workspace there meanwhile.
        let known = self.known.lock().await;
        if is_used(&known, &path, &[]) {
            return None;
        }
        let deleted = match also_full {
            true => tokio::fs::remove_dir_all(&path).await,
            false => tokio::fs::remove_dir(&path).await,
        };
        Some(match deleted {
            Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {
                Cleared::Left("The workspace folder is not empty.".into())
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::warn!(%error, workspace = workspace.workspace_id, "its folder is left");
                Cleared::Left(error.to_string())
            }
            _ => Cleared::Gone,
        })
    }
}

/// Whether an active workspace works in a folder or has it as its worktree, apart from those that are
/// `leaving`. Each of them can be known by another path, through a link. If it is not certain where one leads, the
/// folder counts as used, because it may be deleted otherwise.
pub(super) fn is_used(known: &Workspaces, folder: &Path, leaving: &[String]) -> bool {
    let mut others = known
        .workspaces
        .iter()
        .filter(|one| one.archived_at.is_none() && !leaving.contains(&one.workspace_id));
    let Some(real) = certain_path(folder) else {
        return others.next().is_some();
    };
    let is_in = |path: &str| {
        let path = Path::new(path);
        path.starts_with(folder) || certain_path(path).is_none_or(|path| path.starts_with(&real))
    };
    others.any(|one| is_in(&one.cwd) || one.worktree_root.as_deref().is_some_and(is_in))
}
