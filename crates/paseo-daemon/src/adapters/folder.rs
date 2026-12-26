//! Reads the files of a folder for a client, and nothing outside of that folder.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

use paseo_core::files::{self, Kind, Scan};
use paseo_core::names::by_language;
use rustix::fs::OFlags;

pub mod edit;
mod removing;

/// Bytes that a client gets at a time.
pub const PIECE: usize = 256 * 1024;

/// Enough of a file to tell what it is, if nobody reads it.
const SAMPLE: usize = 8192;

#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error("Access outside of workspace is not allowed")]
    Outside,
    #[error("Requested path is not a file")]
    NoFile,
    #[error("Requested path is not a directory")]
    NoFolder,
    #[error("File changed during transfer")]
    Changed,
    #[error("{}", said(.error, .call, .path))]
    Io {
        error: io::Error,
        call: &'static str,
        path: PathBuf,
    },
}

/// An error in the words that clients know.
pub fn said(error: &io::Error, call: &str, path: &Path) -> String {
    match known(error) {
        Some(reason) => format!("{reason}, {call} '{}'", path.display()),
        None if path.as_os_str().as_bytes().contains(&0) => {
            let path = quoted(&path.to_string_lossy());
            format!(
                "The argument 'path' must be a string, Uint8Array, or URL without null bytes. \
                 Received {path}"
            )
        }
        None => error.to_string(),
    }
}

/// A text as Node.js shows it in an error, cut where it cuts it.
fn quoted(text: &str) -> String {
    const LONGEST: usize = 128;
    let has = |mark| text.contains(mark);
    let mark = match () {
        () if !has('\'') => '\'',
        () if !has('"') => '"',
        () if !has('`') && !text.contains("${") => '`',
        () => '\'',
    };
    let mut shown = String::from(mark);
    for letter in text.chars() {
        match letter {
            '\u{8}' => shown.push_str("\\b"),
            '\t' => shown.push_str("\\t"),
            '\n' => shown.push_str("\\n"),
            '\u{c}' => shown.push_str("\\f"),
            '\r' => shown.push_str("\\r"),
            '\\' => shown.push_str("\\\\"),
            '\'' if mark == '\'' => shown.push_str("\\'"),
            letter if letter.is_control() => {
                shown.push_str(&format!("\\x{:02X}", u32::from(letter)));
            }
            letter => shown.push(letter),
        }
    }
    shown.push(mark);
    // JavaScript counts some letters twice.
    let mut length = 0;
    let end = shown.char_indices().find(|(_, letter)| {
        length += letter.len_utf16();
        length > LONGEST
    });
    match end {
        Some((end, _)) => format!("{}...", &shown[..end]),
        None => shown,
    }
}

/// Why a whole file could not be read, in the same words.
pub fn unread(error: &io::Error, path: &Path) -> String {
    match error.kind() {
        // Only the reading fails, and by then nobody knows the path.
        io::ErrorKind::IsADirectory => "EISDIR: illegal operation on a directory, read".into(),
        _ => said(error, "open", path),
    }
}

fn reason(error: &io::Error) -> String {
    known(error).unwrap_or_else(|| error.to_string())
}

fn known(error: &io::Error) -> Option<String> {
    let (code, words) = match error
        .raw_os_error()
        .map(rustix::io::Errno::from_raw_os_error)
    {
        Some(rustix::io::Errno::NOENT) => ("ENOENT", "no such file or directory"),
        Some(rustix::io::Errno::EXIST) => ("EEXIST", "file already exists"),
        Some(rustix::io::Errno::NOTDIR) => ("ENOTDIR", "not a directory"),
        Some(rustix::io::Errno::ACCESS) => ("EACCES", "permission denied"),
        Some(rustix::io::Errno::PERM) => ("EPERM", "operation not permitted"),
        Some(rustix::io::Errno::NAMETOOLONG) => ("ENAMETOOLONG", "name too long"),
        Some(rustix::io::Errno::NOTEMPTY) => ("ENOTEMPTY", "directory not empty"),
        Some(rustix::io::Errno::INVAL) => ("EINVAL", "invalid argument"),
        Some(rustix::io::Errno::LOOP) => ("ELOOP", "too many symbolic links encountered"),
        _ => return None,
    };
    Some(format!("{code}: {words}"))
}

fn failed(call: &'static str, path: &Path) -> impl FnOnce(io::Error) -> FolderError {
    let path = path.to_owned();
    move |error| FolderError::Io { error, call, path }
}

/// A path that a client asked for, inside the folder it may see.
pub struct Place {
    /// Below the folder, or `.` for the folder itself.
    pub name: String,
    asked: PathBuf,
    real: PathBuf,
}

impl Place {
    /// Where it really is, behind all links.
    pub fn real(&self) -> &Path {
        &self.real
    }

    /// The last part of the path that the client asked for.
    pub fn last_name(&self) -> String {
        let name = self.asked.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }
}

/// Finds `asked` in `folder`. Both are absolute and hold no `..`. A link may lead elsewhere in
/// the folder, but not out of it.
pub fn find(folder: &Path, asked: &Path) -> Result<Place, FolderError> {
    let name = asked.strip_prefix(folder);
    let name = name.map_err(|_| FolderError::Outside)?;
    let real = |path: &Path| fs::canonicalize(path).map_err(failed("realpath", path));
    let whole = real(folder)?;
    let real = match real(asked) {
        Ok(real) if real.starts_with(&whole) => real,
        Ok(_) => return Err(FolderError::Outside),
        // Whoever opens it says what is wrong.
        Err(FolderError::Io { error, .. }) if is_missing(&error) => asked.to_owned(),
        Err(error) => return Err(error),
    };
    Ok(Place {
        name: match name.to_string_lossy() {
            name if name.is_empty() => ".".into(),
            name => name.into_owned(),
        },
        asked: asked.to_owned(),
        real,
    })
}

/// Another value after every change of the file. `None` if it cannot be looked at.
pub fn state(asked: &Path) -> Option<String> {
    fs::metadata(asked).ok().map(|stat| revision(&stat))
}

impl FolderError {
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Io { error, .. } if is_missing(error))
    }
}

fn is_missing(error: &io::Error) -> bool {
    use rustix::io::Errno;
    let error = error.raw_os_error().map(Errno::from_raw_os_error);
    matches!(error, Some(Errno::NOENT | Errno::NOTDIR | Errno::LOOP))
}

pub struct Entry {
    pub name: String,
    pub path: String,
    pub is_folder: bool,
    pub size: u64,
    pub modified_at: String,
}

/// What is in a folder, the newest first. Entries that cannot be read are left out.
pub fn list(folder: &Path, place: &Place) -> Result<Vec<Entry>, FolderError> {
    let about = fs::metadata(&place.real).map_err(failed("stat", &place.real))?;
    if !about.is_dir() {
        return Err(FolderError::NoFolder);
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(&place.real).map_err(failed("scandir", &place.real))? {
        let entry = entry.map_err(failed("scandir", &place.real))?;
        let one = find(folder, &place.asked.join(entry.file_name()));
        let one = one.and_then(|one| {
            let about = fs::metadata(&one.real).map_err(failed("stat", &one.real))?;
            Ok((one, about))
        });
        let (one, about) = match one {
            Ok(found) => found,
            Err(FolderError::Io { error, .. })
                if !is_missing(&error) && error.kind() != io::ErrorKind::PermissionDenied =>
            {
                return Err(failed("stat", &entry.path())(error));
            }
            Err(_) => continue,
        };
        // A folder's times are rounded, and a file's are cut off.
        let modified = nanoseconds(&about) + 500_000;
        entries.push((
            modified.div_euclid(1_000_000),
            Entry {
                name: entry.file_name().to_string_lossy().into_owned(),
                path: one.name,
                is_folder: about.is_dir(),
                size: about.len(),
                modified_at: time(modified),
            },
        ));
    }
    entries
        .sort_by(|(a, one), (b, other)| b.cmp(a).then_with(|| by_language(&one.name, &other.name)));
    Ok(entries.into_iter().map(|(_, entry)| entry).collect())
}

/// What a client hears about a file.
#[derive(Clone)]
pub struct About {
    pub name: String,
    pub kind: Kind,
    pub mime: &'static str,
    pub size: u64,
    pub modified_at: String,
    /// Changes with every change of the file.
    pub revision: String,
}

pub struct Open {
    pub about: About,
    file: File,
}

/// Opens a file, but no link, folder or device.
pub fn plain(path: &Path) -> Result<(File, Metadata), FolderError> {
    let link = OFlags::NOFOLLOW.bits().cast_signed();
    let file = OpenOptions::new().read(true).custom_flags(link).open(path);
    let file = file.map_err(failed("open", path))?;
    let stat = file.metadata().map_err(failed("fstat", path))?;
    match stat.is_file() {
        true => Ok((file, stat)),
        false => Err(FolderError::NoFile),
    }
}

/// Opens a file. Only `whole` reads all of it, to tell whether it is text.
pub fn open(place: &Place, whole: bool) -> Result<Open, FolderError> {
    let (file, stat) = plain(&place.real)?;
    let extension = place.real.extension().unwrap_or_default();
    let extension = extension.to_string_lossy().to_lowercase();
    let (kind, mime) = match files::named(&extension) {
        Some(known) => known,
        None => files::scanned(&extension, is_binary(&file, &stat, whole)?),
    };
    Ok(Open {
        about: About {
            name: place.name.clone(),
            kind,
            mime,
            size: stat.len(),
            modified_at: time(nanoseconds(&stat)),
            revision: revision(&stat),
        },
        file,
    })
}

fn is_binary(file: &File, stat: &Metadata, whole: bool) -> Result<bool, FolderError> {
    let mut scan = Scan::default();
    let mut piece = vec![0; if whole { PIECE } else { SAMPLE }];
    let mut at = 0;
    while at < stat.len() {
        let read = file.read_at(&mut piece, at);
        let read = read.map_err(failed("read", Path::new("")))?;
        if read == 0 {
            return Err(FolderError::Changed);
        }
        if !scan.read(&piece[..read]) {
            return Ok(true);
        }
        at += read as u64;
        if !whole {
            return Ok(scan.part());
        }
    }
    Ok(scan.whole())
}

impl Open {
    /// The bytes from `at`, or `None` after the last ones. An error if the file has changed since
    /// it was opened.
    pub fn piece(&self, at: u64) -> Result<Option<Vec<u8>>, FolderError> {
        let failed = |call| failed(call, Path::new(&self.about.name));
        let left = self.about.size - at;
        if left == 0 {
            let now = self.file.metadata().map_err(failed("fstat"))?;
            let same = revision(&now) == self.about.revision;
            return if same {
                Ok(None)
            } else {
                Err(FolderError::Changed)
            };
        }
        let mut piece = vec![0; usize::try_from(left).unwrap_or(PIECE).min(PIECE)];
        let read = self.file.read_at(&mut piece, at).map_err(failed("read"))?;
        if read == 0 {
            return Err(FolderError::Changed);
        }
        piece.truncate(read);
        Ok(Some(piece))
    }

    /// All of it.
    pub fn bytes(&self) -> Result<Vec<u8>, FolderError> {
        let mut bytes = Vec::new();
        while let Some(piece) = self.piece(bytes.len() as u64)? {
            bytes.extend(piece);
        }
        Ok(bytes)
    }
}

fn nanoseconds(stat: &Metadata) -> i128 {
    i128::from(stat.mtime()) * 1_000_000_000 + i128::from(stat.mtime_nsec())
}

fn time(nanoseconds: i128) -> String {
    let time = jiff::Timestamp::from_millisecond(
        i64::try_from(nanoseconds.div_euclid(1_000_000)).unwrap_or_default(),
    );
    format!("{:.3}", time.unwrap_or_default())
}

fn revision(stat: &Metadata) -> String {
    let (device, number, size) = (stat.dev(), stat.ino(), stat.len());
    format!("{device}:{number}:{size}:{}", nanoseconds(stat))
}

/// Whether `asked` leads to a file in the daemon's own folder that no client may see.
pub fn is_secret(home: &Path, asked: &Path, owner: bool) -> bool {
    let (home, asked) = (settled(home), settled(asked));
    let below = asked.strip_prefix(home);
    below.is_ok_and(|below| {
        let below = below.to_string_lossy();
        files::is_secret(&below) || (!owner && files::is_for_owner(&below))
    })
}

/// Follows links as far as the path exists.
fn settled(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    for base in path.ancestors() {
        if let Ok(real) = fs::canonicalize(base) {
            return real.join(rest.iter().rev().collect::<PathBuf>());
        }
        if let Some(Component::Normal(name)) = base.components().next_back() {
            rest.push(name.to_owned());
        }
    }
    path.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use std::os::unix::fs::symlink;

    // Measured with Node.js 24.
    #[test]
    fn a_text_is_quoted_as_node_does_it() {
        for (text, shown) in [
            ("a\0b", r"'a\x00b'"),
            ("a'b", r#""a'b""#),
            ("a'\"b", r#"`a'"b`"#),
            ("a'\"`b", r#"'a\'"`b'"#),
            ("\\\n\t\u{8}\u{b}\u{7f}\u{80}é", r"'\\\n\t\b\x0B\x7F\x80é'"),
        ] {
            assert_eq!(quoted(text), shown);
        }
        let long = quoted(&format!("{}{}", "😀".repeat(60), "a".repeat(100)));
        assert_eq!(long, format!("'{}{}...", "😀".repeat(60), "a".repeat(7)));
    }

    #[test]
    fn a_link_leads_nowhere_outside_the_folder() {
        let base = TestFolder::new();
        let folder = base.0.join("in");
        fs::create_dir_all(folder.join("sub")).unwrap();
        fs::write(base.0.join("secret"), "x").unwrap();
        fs::write(folder.join("sub/a.txt"), "hello").unwrap();
        symlink("sub", folder.join("inside")).unwrap();
        symlink("../secret", folder.join("outside")).unwrap();
        symlink("nowhere", folder.join("broken")).unwrap();

        let find = |name: &str| super::find(&folder, &folder.join(name));
        let wrong = |name: &str| find(name).err().unwrap().to_string();
        assert_eq!(
            wrong("outside"),
            "Access outside of workspace is not allowed"
        );
        let above = super::find(&folder, &base.0.join("secret"));
        assert!(matches!(above, Err(FolderError::Outside)));
        let missing = open(&find("no").unwrap(), true).err().unwrap();
        let path = folder.join("no");
        let words = format!(
            "ENOENT: no such file or directory, open '{}'",
            path.display()
        );
        assert_eq!(missing.to_string(), words);
        let sub = open(&find("sub").unwrap(), true);
        assert!(matches!(sub, Err(FolderError::NoFile)));

        let entries = list(&folder, &find(".").unwrap()).unwrap();
        let mut names: Vec<_> = entries.iter().map(|e| (&*e.path, e.is_folder)).collect();
        names.sort_unstable();
        assert_eq!(names, [("inside", true), ("sub", true)]);
        let entries = list(&folder, &find("inside").unwrap()).unwrap();
        assert_eq!((&*entries[0].path, entries[0].size), ("inside/a.txt", 5));
    }

    #[test]
    fn a_file_that_changes_is_not_mixed_up() {
        let base = TestFolder::new();
        let path = base.0.join("a.txt");
        fs::write(&path, "hello").unwrap();
        let file = open(&find(&base.0, &path).unwrap(), true).unwrap();
        assert_eq!(file.bytes().unwrap(), b"hello");
        fs::write(&path, "hello there").unwrap();
        assert!(matches!(file.bytes(), Err(FolderError::Changed)));
    }

    #[test]
    fn keys_stay_hidden_behind_links() {
        let base = TestFolder::new();
        fs::write(base.0.join("daemon-keypair.json"), "{}").unwrap();
        fs::write(base.0.join("config.json"), "{}").unwrap();
        fs::create_dir(base.0.join("work")).unwrap();
        symlink("../daemon-keypair.json", base.0.join("work/key")).unwrap();
        for (name, secret, for_owner) in [
            ("daemon-keypair.json", true, true),
            ("work/key", true, true),
            ("local-credential.1.tmp", true, true),
            ("config.json", false, true),
            ("work", false, true),
            ("", false, true),
            ("plans/a.md", false, false),
            ("../elsewhere", false, false),
        ] {
            let hidden = |owner| is_secret(&base.0, &base.0.join(name), owner);
            assert_eq!((hidden(true), hidden(false)), (secret, for_owner), "{name}");
        }
    }
}
