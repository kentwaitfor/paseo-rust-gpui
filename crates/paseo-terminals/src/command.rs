//! Looks for a program before it is started, because a terminal cannot tell a program that is
//! missing from one that failed.

use std::path::{Path, PathBuf};

use rustix::fs::{Access, access};

/// Looks where the system will look: from the terminal's folder, with the terminal's `PATH`.
pub fn is_there(program: &str, cwd: &Path, path: Option<&str>) -> bool {
    let can_run = |file: PathBuf| file.is_file() && access(&file, Access::EXEC_OK).is_ok();
    if program.contains('/') {
        return can_run(cwd.join(program));
    }
    let mut folders = path.into_iter().flat_map(|path| path.split(':'));
    !program.is_empty() && folders.any(|folder| can_run(cwd.join(folder).join(program)))
}
