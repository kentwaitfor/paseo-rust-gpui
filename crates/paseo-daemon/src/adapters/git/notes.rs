//! Reads what Paseo wrote down about its worktrees, without running Git.

use std::io;
use std::path::{Path, PathBuf};

use paseo_core::git::{NOTE, Note};

use super::worktrees::real;
use crate::adapters::files;

/// The note about the worktree around a folder.
pub struct Noted {
    path: PathBuf,
    pub note: Note,
}

/// `None` if Paseo did not make the worktree around `folder`.
pub fn noted(folder: &str) -> Option<Noted> {
    let around = Path::new(folder).ancestors();
    let link = around.map(|folder| folder.join(".git"));
    let link = link.into_iter().find(|link| link.exists())?;
    // The first folder of a repository has a folder there.
    let own = std::fs::read_to_string(&link).ok()?;
    let own = link.parent()?.join(own.strip_prefix("gitdir:")?.trim());
    // Somebody can copy a worktree with its link. Git does not know the copy.
    let known = std::fs::read_to_string(own.join("gitdir")).ok()?;
    let known = own.join(known.trim());
    if real(&known.to_string_lossy()) != real(&link.to_string_lossy()) {
        return None;
    }
    let path = own.join(NOTE);
    let note = Note::read(&std::fs::read_to_string(&path).ok()?)?;
    Some(Noted { path, note })
}

impl Noted {
    pub fn keep(&self, note: &Note) -> io::Result<()> {
        files::write_private(&self.path, note.to_string())
    }
}

/// What the worktree around a folder is compared with, if Paseo wrote that down.
pub(super) fn kept_base(folder: &str) -> Option<String> {
    noted(folder)?.note.base().map(str::to_owned)
}
