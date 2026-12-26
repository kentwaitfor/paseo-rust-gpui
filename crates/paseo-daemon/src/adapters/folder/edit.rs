//! Changes the files of a folder for a client, and nothing outside of that folder.

use std::fs::{self, File, FileTimes, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::{
    FolderError, Place, failed, is_missing, nanoseconds, plain, reason, removing, revision, time,
};
use crate::adapters::git;
use paseo_core::files::Scan;

/// Larger files are not for an editor.
const LONGEST: u64 = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("File is too large to edit")]
    TooLarge,
    #[error("Binary files cannot be edited")]
    Binary,
    #[error("Invalid name")]
    Name,
    #[error("Name cannot contain path separators")]
    Separators,
    #[error("Parent path is not a directory")]
    NoParent,
    #[error("\"{0}\" already exists")]
    Exists(String),
    #[error("File or folder no longer exists")]
    Gone,
    #[error("Cannot {0} the workspace root")]
    Whole(&'static str),
    #[error("Cannot copy {what}: cp returned EINVAL (cannot copy {what}: {to}) {to}", to = .to.display())]
    NoFile { what: &'static str, to: PathBuf },
    #[error(transparent)]
    Folder(#[from] FolderError),
    #[error("{}, {call} '{}' -> '{}'", reason(.error), .from.display(), .to.display())]
    Move {
        error: io::Error,
        call: &'static str,
        from: PathBuf,
        to: PathBuf,
    },
    #[error(transparent)]
    Git(#[from] git::Failure),
}

/// Why something that was there a moment ago cannot be changed.
fn gone(error: impl Into<EditError>) -> EditError {
    match error.into() {
        EditError::Folder(error) if error.is_missing() => EditError::Gone,
        EditError::Move { error, .. } if is_missing(&error) => EditError::Gone,
        error => error,
    }
}

/// A file as it was at some moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub size: u64,
    pub modified_at: String,
    pub revision: String,
}

impl Version {
    fn of(stat: &fs::Metadata) -> Self {
        Self {
            size: stat.len(),
            modified_at: time(nanoseconds(stat)),
            revision: revision(stat),
        }
    }
}

/// The version of a file that a client changed.
pub struct Before<'a> {
    pub modified_at: &'a str,
    /// Tells more than the time, but not every client knows it.
    pub revision: Option<&'a str>,
}

impl Before<'_> {
    fn is(&self, version: &Version) -> bool {
        match self.revision.filter(|revision| !revision.is_empty()) {
            Some(revision) => version.revision == revision,
            None => version.modified_at == self.modified_at,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Written {
    Done(Version),
    /// Somebody else changed the file in the meantime. `None` if it is gone.
    Conflict(Option<Version>),
}

/// Writes a file that is there already, unless it is not as in `before` any more. Only text may
/// replace text.
pub fn write(
    place: Result<Place, FolderError>,
    bytes: &[u8],
    is_text: bool,
    before: &Before,
) -> Result<Written, EditError> {
    if bytes.len() as u64 > LONGEST {
        return Err(EditError::TooLarge);
    }
    let read = || {
        let place = place?;
        let (file, stat) = plain(&place.real)?;
        if stat.len() > LONGEST {
            return Err(EditError::TooLarge);
        }
        if is_text && !holds_text(file, &place.real)? {
            return Err(EditError::Binary);
        }
        Ok((place, stat))
    };
    let (place, stat) = match read() {
        Err(EditError::Folder(error)) if error.is_missing() => return Ok(Written::Conflict(None)),
        found => found?,
    };
    let version = Version::of(&stat);
    if !before.is(&version) {
        return Ok(Written::Conflict(Some(version)));
    }
    let draft = format!(".paseo-{}.tmp", uuid::Uuid::new_v4());
    let draft = place.real.with_file_name(draft);
    let written = replace(&place.real, &draft, bytes, stat.mode() & 0o7777, before);
    if !matches!(written, Ok(Written::Done(_))) {
        let _ = fs::remove_file(&draft);
    }
    written
}

fn holds_text(mut file: File, path: &Path) -> Result<bool, FolderError> {
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(failed("read", path))?;
    let mut scan = Scan::default();
    scan.read(&bytes);
    Ok(!scan.whole())
}

fn replace(
    path: &Path,
    draft: &Path,
    bytes: &[u8],
    mode: u32,
    before: &Before,
) -> Result<Written, EditError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(draft)
        .map_err(failed("open", draft))?;
    // What the user usually takes away from new files belongs to this one.
    file.set_permissions(Permissions::from_mode(mode))
        .map_err(failed("fchmod", draft))?;
    file.write_all(bytes).map_err(failed("write", draft))?;
    file.sync_all().map_err(failed("fsync", draft))?;
    drop(file);
    let version = || fs::metadata(path).map(|stat| Version::of(&stat));
    let latest = version().map_err(failed("stat", path))?;
    if !before.is(&latest) {
        return Ok(Written::Conflict(Some(latest)));
    }
    rename(draft, path)?;
    Ok(Written::Done(version().map_err(failed("stat", path))?))
}

fn rename(from: &Path, to: &Path) -> Result<(), EditError> {
    fs::rename(from, to).map_err(not_moved("rename", from, to))
}

fn not_moved(call: &'static str, from: &Path, to: &Path) -> impl FnOnce(io::Error) -> EditError {
    let (from, to) = (from.to_owned(), to.to_owned());
    move |error| EditError::Move {
        error,
        call,
        from,
        to,
    }
}

/// The name for something in a folder.
fn checked(name: &str) -> Result<&str, EditError> {
    match name.trim() {
        "" | "." | ".." => Err(EditError::Name),
        name if name.contains(['/', '\\']) => Err(EditError::Separators),
        name => Ok(name),
    }
}

/// A path below the folder, next to another one.
fn beside(path: &str, name: &str) -> String {
    let beside = Path::new(path).with_file_name(name);
    beside.to_string_lossy().into_owned()
}

/// Makes an empty file or folder. Returns its path below the folder.
pub fn make(
    place: Result<Place, FolderError>,
    name: &str,
    is_folder: bool,
) -> Result<String, EditError> {
    let name = checked(name)?;
    let parent = place?;
    let stat = fs::metadata(&parent.real).map_err(failed("stat", &parent.real))?;
    if !stat.is_dir() {
        return Err(EditError::NoParent);
    }
    let path = parent.real.join(name);
    let (call, made) = match is_folder {
        true => ("mkdir", fs::create_dir(&path)),
        false => {
            let mut new = OpenOptions::new();
            new.write(true).create_new(true).mode(0o644);
            ("open", new.open(&path).map(drop))
        }
    };
    made.map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => EditError::Exists(name.into()),
        _ => failed(call, &path)(error).into(),
    })?;
    Ok(match &*parent.name {
        "." => name.into(),
        parent => format!("{parent}/{name}"),
    })
}

/// Something that gets another name.
pub struct Renaming {
    from: Place,
    to: PathBuf,
    /// Below the folder.
    name: String,
}

/// Checks a new name for something, without changing anything.
pub fn check_rename(
    folder: &Path,
    place: Result<Place, FolderError>,
    name: &str,
) -> Result<Renaming, EditError> {
    let name = checked(name)?;
    let from = place.map_err(gone)?;
    not_whole(folder, &from, "rename")?;
    let to = from.asked.with_file_name(name);
    let look = |path: &Path| fs::symlink_metadata(path).map_err(failed("lstat", path));
    let stat = look(&from.asked).map_err(gone)?;
    match look(&to) {
        Ok(there) => {
            // Some disks know a name whatever its capitals. Then this is the same file.
            let is_same = (stat.dev(), stat.ino()) == (there.dev(), there.ino())
                && lower(&from.asked) == lower(&to);
            if !is_same {
                return Err(EditError::Exists(name.into()));
            }
        }
        Err(error) if error.is_missing() => {}
        Err(error) => return Err(error.into()),
    }
    Ok(Renaming {
        name: beside(&from.name, name),
        from,
        to,
    })
}

fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

impl Renaming {
    /// Renames it, and tells Git if that knows it. Returns the new path below the folder.
    pub async fn run(self, folder: &Path) -> Result<String, EditError> {
        if self.name == self.from.name {
            return Ok(self.name);
        }
        let real = fs::canonicalize(folder).map_err(failed("realpath", folder));
        let real = real.map_err(gone)?.to_string_lossy().into_owned();
        if !git::rename_file(&real, &self.from.name, &self.name).await? {
            rename(&self.from.asked, &self.to).map_err(gone)?;
        }
        Ok(self.name)
    }
}

fn not_whole(folder: &Path, place: &Place, what: &'static str) -> Result<(), EditError> {
    let real = fs::canonicalize(folder).map_err(failed("realpath", folder));
    match real.map_err(gone)? == place.real {
        true => Err(EditError::Whole(what)),
        false => Ok(()),
    }
}

/// Copies a file or a folder next to itself, under a free name. Returns its path below the folder.
pub fn duplicate(folder: &Path, place: Result<Place, FolderError>) -> Result<String, EditError> {
    let from = place.map_err(gone)?;
    not_whole(folder, &from, "duplicate")?;
    let stat = fs::symlink_metadata(&from.asked).map_err(failed("lstat", &from.asked));
    let is_folder = stat.map_err(gone)?.is_dir();
    let (stem, end) = match (from.asked.file_stem(), from.asked.extension()) {
        (Some(stem), Some(end)) if !is_folder => (
            stem.to_string_lossy(),
            format!(".{}", end.to_string_lossy()),
        ),
        _ => {
            let name = from.asked.file_name().unwrap_or_default();
            (name.to_string_lossy(), String::new())
        }
    };
    let mut count = 1;
    let (name, to) = loop {
        let name = match count {
            1 => format!("{stem} copy{end}"),
            count => format!("{stem} copy {count}{end}"),
        };
        let to = from.asked.with_file_name(&name);
        match fs::symlink_metadata(&to).map_err(failed("lstat", &to)) {
            Ok(_) => count += 1,
            Err(error) if error.is_missing() => break (name, to),
            Err(error) => return Err(error.into()),
        }
    };
    copy(&from.asked, &to).map_err(gone)?;
    Ok(beside(&from.name, &name))
}

/// Copies with rights and times. Links stay as they are.
fn copy(from: &Path, to: &Path) -> Result<(), EditError> {
    let stat = fs::symlink_metadata(from).map_err(failed("lstat", from))?;
    let kind = stat.file_type();
    if kind.is_symlink() {
        let target = fs::read_link(from).map_err(failed("readlink", from))?;
        let linked = std::os::unix::fs::symlink(target, to);
        return Ok(linked.map_err(failed("symlink", to))?);
    }
    if kind.is_dir() {
        // It gets its rights at the end, because they could forbid the copies.
        fs::create_dir(to).map_err(failed("mkdir", to))?;
        for entry in fs::read_dir(from).map_err(failed("scandir", from))? {
            let name = entry.map_err(failed("scandir", from))?.file_name();
            copy(&from.join(&name), &to.join(&name))?;
        }
        let set = fs::set_permissions(to, stat.permissions());
        return Ok(set.map_err(failed("chmod", to))?);
    }
    // Reading these could take forever.
    let what = match kind {
        kind if kind.is_fifo() => Some("a FIFO pipe"),
        kind if kind.is_socket() => Some("a socket file"),
        kind if !kind.is_file() => Some("an unknown file type"),
        _ => None,
    };
    if let Some(what) = what {
        let to = to.to_owned();
        return Err(EditError::NoFile { what, to });
    }
    fs::copy(from, to).map_err(not_moved("copyfile", from, to))?;
    let times = (stat.accessed(), stat.modified());
    if let (Ok(accessed), Ok(modified)) = times {
        let times = FileTimes::new()
            .set_accessed(accessed)
            .set_modified(modified);
        let set = File::open(to).and_then(|file| file.set_times(times));
        set.map_err(failed("utime", to))?;
    }
    Ok(())
}

/// Deletes a file, a link or a whole folder. What a link leads to stays. Returns its path below
/// the folder.
pub fn delete(folder: &Path, place: Result<Place, FolderError>) -> Result<String, EditError> {
    let place = place.map_err(gone)?;
    not_whole(folder, &place, "delete")?;
    let path = &place.asked;
    let stat = fs::symlink_metadata(path).map_err(failed("lstat", path));
    let deleted = match stat.map_err(gone)?.is_dir() {
        true => removing::remove(path),
        false => fs::remove_file(path).map_err(failed("unlink", path)),
    };
    deleted.map_err(gone)?;
    Ok(place.name)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::folder::find;

    fn version(path: &Path) -> Version {
        Version::of(&fs::metadata(path).unwrap())
    }

    #[test]
    fn a_file_is_only_replaced_as_the_client_knows_it() {
        let base = TestFolder::new();
        let path = base.0.join("a.sh");
        fs::write(&path, "one").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o750)).unwrap();
        let first = version(&path);
        let write = |text: &str, known: &Version| {
            let before = Before {
                modified_at: &known.modified_at,
                revision: Some(&known.revision),
            };
            write(find(&base.0, &path), text.as_bytes(), true, &before)
        };
        let Ok(Written::Done(second)) = write("two", &first) else {
            panic!("not written")
        };
        assert_eq!(second, version(&path));
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7777, 0o750);
        let late = write("three", &first).unwrap();
        assert_eq!(late, Written::Conflict(Some(second.clone())));
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");

        fs::write(&path, b"\0").unwrap();
        assert!(matches!(
            write("x", &version(&path)),
            Err(EditError::Binary)
        ));
        fs::remove_file(&path).unwrap();
        assert_eq!(write("x", &second).unwrap(), Written::Conflict(None));
        // No draft stays behind.
        assert_eq!(fs::read_dir(&base.0).unwrap().count(), 0);
    }

    #[test]
    fn what_a_link_leads_to_stays() {
        let base = TestFolder::new();
        fs::create_dir_all(base.0.join("sub")).unwrap();
        fs::write(base.0.join("sub/a.txt"), "a").unwrap();
        symlink("sub", base.0.join("link")).unwrap();
        symlink(".", base.0.join("self")).unwrap();
        let find = |name: &str| find(&base.0, &base.0.join(name));
        assert_eq!(delete(&base.0, find("link")).unwrap(), "link");
        assert!(base.0.join("sub/a.txt").exists());
        for whole in [".", "self"] {
            assert!(matches!(
                delete(&base.0, find(whole)),
                Err(EditError::Whole("delete"))
            ));
        }
        assert_eq!(delete(&base.0, find("sub")).unwrap(), "sub");
        assert!(matches!(delete(&base.0, find("sub")), Err(EditError::Gone)));
    }

    #[test]
    fn what_may_not_be_deleted_is_named() {
        let base = TestFolder::new();
        let path = |name: &str| base.0.join(name);
        for name in ["in/deep/file", "in/other/file", "in/plain"] {
            fs::create_dir_all(path(name).parent().unwrap()).unwrap();
            fs::write(path(name), "a").unwrap();
        }
        let delete = |mode, locked: &str| {
            fs::set_permissions(path(locked), Permissions::from_mode(mode)).unwrap();
            let deleted = delete(&base.0, find(&base.0, &path("in")));
            fs::set_permissions(path(locked), Permissions::from_mode(0o755)).unwrap();
            deleted.unwrap_err().to_string()
        };
        let says = |call: &str, name: &str| {
            format!(
                "EACCES: permission denied, {call} '{}'",
                path(name).display()
            )
        };
        // Tests can run as root, who may delete everything.
        if rustix::process::geteuid().is_root() {
            return;
        }
        assert_eq!(delete(0o555, "."), says("rmdir", "in"));
        assert!(path("in/plain").exists() && path("in/other/file").exists());
        assert_eq!(delete(0o555, "in/deep"), says("unlink", "in/deep/file"));
        assert!(!path("in/plain").exists() && !path("in/other").exists());
        assert_eq!(delete(0o000, "in/deep"), says("scandir", "in/deep"));
        assert_eq!(delete(0o555, "in"), says("rmdir", "in/deep"));
        assert!(path("in/deep/file").exists());
    }

    #[test]
    fn a_copy_gets_a_free_name() {
        let base = TestFolder::new();
        fs::create_dir_all(base.0.join("sub.d")).unwrap();
        for name in ["a.tar.gz", ".env", "sub.d/x"] {
            fs::write(base.0.join(name), "a").unwrap();
        }
        for (name, copy) in [
            ("a.tar.gz", "a.tar copy.gz"),
            ("a.tar.gz", "a.tar copy 2.gz"),
            (".env", ".env copy"),
            ("sub.d", "sub.d copy"),
            ("sub.d/x", "sub.d/x copy"),
        ] {
            let made = duplicate(&base.0, find(&base.0, &base.0.join(name)));
            assert_eq!(made.unwrap(), copy);
        }
        assert!(base.0.join("sub.d copy/x").exists());
    }

    #[tokio::test]
    async fn a_new_name_is_free_or_differs_in_capitals() {
        let base = TestFolder::new();
        for name in ["a", "b"] {
            fs::write(base.0.join(name), name).unwrap();
        }
        let check = |name| check_rename(&base.0, find(&base.0, &base.0.join("a")), name);
        assert!(matches!(check("b"), Err(EditError::Exists(_))));
        assert!(matches!(check("x/y"), Err(EditError::Separators)));
        assert_eq!(check(" A ").unwrap().run(&base.0).await.unwrap(), "A");
        assert_eq!(fs::read_to_string(base.0.join("A")).unwrap(), "a");
    }
}
