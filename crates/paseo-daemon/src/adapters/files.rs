//! Files only the user can read, replaced in one step so that a crash never leaves half of one.

use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub fn private_folder(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    fs::set_permissions(path, Permissions::from_mode(0o700))
}

/// Makes the file if it is not there, and closes it to others if it is.
pub fn private_file(path: &Path) -> io::Result<()> {
    OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(path)?;
    fs::set_permissions(path, Permissions::from_mode(0o600))
}

/// The text of a file, or `None` if there is no such file.
pub fn read_optional(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn write_private(path: &Path, content: impl AsRef<[u8]>) -> io::Result<()> {
    // Renaming onto a link would replace the link, so write to the file it points at.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let draft = target.with_file_name(format!(".{name}.{}", uuid::Uuid::new_v4()));
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&draft)?;
        file.write_all(content.as_ref())?;
        file.sync_all()?;
        fs::rename(&draft, &target)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&draft);
    }
    written
}

/// Whether two paths lead to the same folder.
pub fn same_folder(a: &str, b: &str) -> bool {
    let real = |path: &str| fs::canonicalize(path).unwrap_or_else(|_| path.into());
    a == b || real(a) == real(b)
}

/// A path with every link followed, or the path itself if it is gone.
pub fn real_path(path: &str) -> String {
    let real = fs::canonicalize(path);
    real.map_or_else(|_| path.into(), |real| real.to_string_lossy().into_owned())
}

/// Where a path leads with every link followed, also if its last parts do not exist yet. `None` if that is not
/// certain, as with a folder that nobody may look into or a link to nowhere.
pub fn certain_path(path: &Path) -> Option<PathBuf> {
    match fs::canonicalize(path) {
        Ok(real) => Some(real),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // A link that is there leads to something that is gone.
            let is_gone = fs::symlink_metadata(path)
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
            let name = path.file_name().filter(|_| is_gone)?;
            Some(certain_path(path.parent()?)?.join(name))
        }
        Err(_) => None,
    }
}

/// Whether two paths are the same entry on disk, such as two spellings that differ in case.
pub fn same_file(a: &Path, b: &Path) -> bool {
    let entry = |path| fs::symlink_metadata(path).map(|found| (found.dev(), found.ino()));
    a == b || matches!((entry(a), entry(b)), (Ok(a), Ok(b)) if a == b)
}

/// A folder that is deleted at the end of a test.
#[cfg(test)]
pub struct TestFolder(pub PathBuf);

#[cfg(test)]
impl TestFolder {
    pub fn new() -> Self {
        Self::below(&std::env::temp_dir())
    }

    /// For sockets: the path of one has to be short, and that of the temporary folder of macOS is not.
    pub fn short() -> Self {
        Self::below(std::path::Path::new("/tmp"))
    }

    fn below(parent: &std::path::Path) -> Self {
        let name = format!("paseo-test-{}", uuid::Uuid::new_v4());
        let path = parent.join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

#[cfg(test)]
impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
