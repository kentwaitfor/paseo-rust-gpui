//! Reads what Paseo wrote down about its worktrees, without running Git.

use std::fs::OpenOptions;
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use paseo_core::git::{BadNote, LONGEST_NOTE, NOTE, Note};

use super::worktrees::{is_below, is_placed, real};
use crate::adapters::files;

/// The note about the worktree around a folder.
pub struct Noted {
    /// The top folder of the worktree.
    root: PathBuf,
    path: PathBuf,
    pub note: Note,
}

/// Why a note that is there says nothing.
#[derive(Debug, thiserror::Error)]
pub enum UnreadNote {
    #[error(transparent)]
    Bad(#[from] BadNote),
    #[error("Invalid Paseo worktree metadata file: {}", .0.display())]
    NoFile(PathBuf),
    #[error(transparent)]
    System(#[from] io::Error),
}

/// `None` if Paseo did not make the worktree around `folder`.
pub fn noted(folder: &str) -> Result<Option<Noted>, UnreadNote> {
    let Some((root, path)) = place(folder) else {
        return Ok(None);
    };
    let note = match read(&path) {
        Err(UnreadNote::System(error)) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(None);
        }
        read => Note::read(&read?).map_err(UnreadNote::from)?,
    };
    Ok(Some(Noted { root, path, note }))
}

/// The top of the worktree around a folder, and where the note about it would be. `None` if there is no worktree.
fn place(folder: &str) -> Option<(PathBuf, PathBuf)> {
    let around = Path::new(folder).ancestors();
    let link = around.map(|folder| folder.join(".git"));
    let link = link.into_iter().find(|link| link.exists())?;
    // The first folder of a repository has a folder there.
    let own = std::fs::read_to_string(&link).ok()?;
    let root = link.parent()?;
    let own = root.join(own.strip_prefix("gitdir:")?.trim());
    // Somebody can copy a worktree with its link. Git does not know the copy.
    let known = std::fs::read_to_string(own.join("gitdir")).ok()?;
    let known = own.join(known.trim());
    let is_known = real(&known.to_string_lossy()) == real(&link.to_string_lossy());
    is_known.then(|| (root.to_owned(), own.join(NOTE)))
}

fn read(path: &Path) -> Result<String, UnreadNote> {
    let mut options = OpenOptions::new();
    // Nobody may ever write to a pipe that is there.
    let nonblocking = rustix::fs::OFlags::NONBLOCK.bits() as i32;
    let file = options.read(true).custom_flags(nonblocking).open(path)?;
    let no_file = || UnreadNote::NoFile(path.to_owned());
    if !file.metadata()?.is_file() {
        return Err(no_file());
    }
    let mut bytes = vec![];
    let length = file.take(LONGEST_NOTE as u64 + 1).read_to_end(&mut bytes)?;
    match length > LONGEST_NOTE {
        true => Err(no_file()),
        false => Ok(String::from_utf8_lossy(&bytes).into_owned()),
    }
}

impl Noted {
    /// Whether a folder is in the worktree.
    pub(super) fn is_around(&self, folder: &Path) -> bool {
        is_below(&folder.to_string_lossy(), &self.root)
    }

    pub fn keep(&self, note: &Note) -> io::Result<()> {
        files::write_private(&self.path, note.to_string())
    }
}

/// What the worktree around a folder is compared with, if Paseo wrote that down. `all` has the worktrees
/// that Paseo made.
pub(super) fn kept_base(folder: &str, all: &Path) -> Result<Option<String>, UnreadNote> {
    Ok(kept(folder, all)?.map(|note| note.base().to_owned()))
}

/// What Paseo wrote down about the worktree around a folder.
pub(super) fn kept(folder: &str, all: &Path) -> Result<Option<Note>, UnreadNote> {
    match noted(folder) {
        Ok(noted) => Ok(noted.map(|noted| noted.note)),
        Err(error) if is_placed(folder, all) => Err(error),
        // Nothing else says that Paseo made it.
        Err(_) => Ok(None),
    }
}

/// Changes the note about the worktree around a folder. `false` if there is no note, or nothing to
/// change.
pub fn change(folder: &str, change: impl FnOnce(Note) -> Option<Note>) -> Result<bool, UnreadNote> {
    /// Held while a note changes, because different things write into it at the same time.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(noted) = noted(folder)? else {
        return Ok(false);
    };
    let changed = change(noted.note.clone());
    if let Some(note) = &changed {
        noted.keep(note)?;
    }
    Ok(changed.is_some())
}

/// Writes down that the branch of the worktree around a folder has another name.
pub(super) fn rename(folder: &str, before: &str, now: &str) -> Result<(), UnreadNote> {
    change(folder, |note| note.renamed(before, now)).map(drop)
}
