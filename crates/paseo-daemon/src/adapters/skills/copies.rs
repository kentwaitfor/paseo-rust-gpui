//! Copies of folders with everything that is in them, also links and the times of files.

use std::fs::{self, FileTimes, FileType};
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;

use super::{Done, failed};

/// What is at a path itself, not what a link there leads to. `None` if nothing is there.
pub fn kind_of(path: &Path) -> Done<Option<FileType>> {
    match fs::symlink_metadata(path) {
        Ok(found) => Ok(Some(found.file_type())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failed("lstat", path)(error)),
    }
}

/// Whether anything is there, also a link that leads nowhere. `false` if nobody can tell.
pub fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Removes a file, a link or a folder with everything in it, if there is one.
pub fn remove(path: &Path) -> Done {
    let removed = match kind_of(path)? {
        None => return Ok(()),
        Some(kind) if kind.is_dir() => fs::remove_dir_all(path),
        Some(_) => fs::remove_file(path),
    };
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed("rm", path)(error)),
        _ => Ok(()),
    }
}

/// Copies to a path where nothing is yet, and makes the folder that it is in.
pub fn copy(from: &Path, to: &Path) -> Done {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(failed("mkdir", folder))?;
    }
    copy_entry(from, to)
}

fn copy_entry(from: &Path, to: &Path) -> Done {
    let found = fs::symlink_metadata(from).map_err(failed("lstat", from))?;
    let kind = found.file_type();
    if kind.is_symlink() {
        let target = fs::read_link(from).map_err(failed("readlink", from))?;
        return symlink(target, to).map_err(failed("symlink", to));
    }
    if kind.is_dir() {
        fs::create_dir_all(to).map_err(failed("mkdir", to))?;
        for entry in fs::read_dir(from).map_err(failed("opendir", from))? {
            let entry = entry.map_err(failed("opendir", from))?;
            copy_entry(&entry.path(), &to.join(entry.file_name()))?;
        }
        return fs::set_permissions(to, found.permissions()).map_err(failed("chmod", to));
    }
    if !kind.is_file() {
        // Reading a pipe would wait for ever.
        return Err(failed("cp", from)(io::ErrorKind::InvalidInput.into()));
    }
    fs::copy(from, to).map_err(failed("cp", to))?;
    let times = (|| {
        let times = FileTimes::new()
            .set_accessed(found.accessed()?)
            .set_modified(found.modified()?);
        // This also works for a file that is read-only.
        fs::File::open(to)?.set_times(times)
    })();
    times.map_err(failed("utime", to))
}
