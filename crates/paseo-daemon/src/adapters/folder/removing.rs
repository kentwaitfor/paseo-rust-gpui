//! Deletes a folder with all that is in it, in the order of Node.js. So what stays when a part
//! cannot be deleted, and the part that the client is told about, are the same as in Paseo.

use std::ffi::OsStr;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, openat, statat, unlinkat};
use rustix::io::Errno;

use super::{FolderError, failed};

/// Tries the folder itself first. If it may not be deleted, nothing in it is touched. If a part of
/// it cannot be deleted, everything else in it goes all the same. The first error is told.
///
/// Each part is reached through the open folder above it. So a folder that somebody replaces by a
/// link in the meantime leads nowhere else.
pub fn remove(path: &Path) -> Result<(), FolderError> {
    let place = At {
        folder: CWD,
        name: path.as_os_str(),
        path,
    };
    match place.remove_empty() {
        Err(error) if is_full(error) => place.remove_full(),
        removed => removed.map_err(|error| place.failed("rmdir", error)),
    }
}

/// Something in an open folder.
struct At<'a> {
    folder: BorrowedFd<'a>,
    name: &'a OsStr,
    /// The whole path, for errors.
    path: &'a Path,
}

/// Some systems have other words for a folder that is not empty.
fn is_full(error: Errno) -> bool {
    [Errno::NOTEMPTY, Errno::EXIST, Errno::PERM].contains(&error)
}

impl At<'_> {
    fn failed(&self, call: &'static str, error: Errno) -> FolderError {
        failed(call, self.path)(io::Error::from(error))
    }

    fn remove_empty(&self) -> Result<(), Errno> {
        unlinkat(self.folder, self.name, AtFlags::REMOVEDIR)
    }

    fn open(&self) -> Result<OwnedFd, Errno> {
        let how = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        openat(self.folder, self.name, how, Mode::empty())
    }

    fn remove_full(&self) -> Result<(), FolderError> {
        let open = self.open().map_err(|error| self.failed("scandir", error))?;
        let names = names(&open).map_err(|error| self.failed("scandir", error))?;
        let mut problem = None;
        let mut full = vec![];
        // Node.js begins with all of them at once, and needs longer for a full folder.
        for name in &names {
            let path = self.path.join(OsStr::from_bytes(name));
            let child = At {
                folder: open.as_fd(),
                name: OsStr::from_bytes(name),
                path: &path,
            };
            match child.remove_simple() {
                Ok(true) => {}
                Ok(false) => full.push(name),
                Err(error) => {
                    problem.get_or_insert(error);
                }
            }
        }
        for name in full {
            let path = self.path.join(OsStr::from_bytes(name));
            let child = At {
                folder: open.as_fd(),
                name: OsStr::from_bytes(name),
                path: &path,
            };
            if let Err(error) = child.remove_full() {
                problem.get_or_insert(error);
            }
        }
        match problem {
            Some(problem) => Err(problem),
            None => self
                .remove_empty()
                .map_err(|error| self.failed("rmdir", error)),
        }
    }

    /// `false` for a folder that is not empty.
    fn remove_simple(&self) -> Result<bool, FolderError> {
        let kind = match statat(self.folder, self.name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => FileType::from_raw_mode(stat.st_mode),
            Err(Errno::NOENT) => return Ok(true),
            Err(error) => return Err(self.failed("lstat", error)),
        };
        let (call, removed) = match kind {
            FileType::Directory => ("rmdir", self.remove_empty()),
            _ => ("unlink", unlinkat(self.folder, self.name, AtFlags::empty())),
        };
        match removed {
            Ok(()) | Err(Errno::NOENT) => Ok(true),
            Err(error) if kind == FileType::Directory && is_full(error) => Ok(false),
            Err(error) => Err(self.failed(call, error)),
        }
    }
}

fn names(folder: &OwnedFd) -> Result<Vec<Vec<u8>>, Errno> {
    let mut names = vec![];
    for entry in Dir::read_from(folder)? {
        let name = entry?.file_name().to_bytes().to_owned();
        if name != b"." && name != b".." {
            names.push(name);
        }
    }
    Ok(names)
}
