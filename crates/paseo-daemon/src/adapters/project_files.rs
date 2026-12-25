//! The `paseo.json` of a project on disk. Everything here waits for the disk.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use paseo_core::project_config::LARGEST;
use rustix::fs::OFlags;
use serde_json::Value;

const NAME: &str = "paseo.json";

/// Which version of the file this is, as clients know it.
#[derive(Debug, Clone, Copy)]
pub struct Revision {
    /// In milliseconds, with a fraction.
    pub modified: f64,
    pub size: u64,
}

/// Another value after every change of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Print {
    is_link: bool,
    file: Option<Stamp>,
}

impl PartialEq for Revision {
    /// The last digit of the time can be another one after the way to a client and back.
    fn eq(&self, other: &Self) -> bool {
        (self.modified - other.modified).abs() < 0.001 && self.size == other.size
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    device: u64,
    number: u64,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl From<&Metadata> for Stamp {
    fn from(about: &Metadata) -> Self {
        Self {
            device: about.dev(),
            number: about.ino(),
            size: about.size(),
            modified: (about.mtime(), about.mtime_nsec()),
            changed: (about.ctime(), about.ctime_nsec()),
        }
    }
}

impl Print {
    pub fn revision(self) -> Option<Revision> {
        self.file.map(|file| {
            let (seconds, rest) = file.modified;
            Revision {
                modified: seconds as f64 * 1000.0 + rest as f64 / 1_000_000.0,
                size: file.size,
            }
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// Somebody writes to the file. The next look at it can go well.
    #[error("paseo.json changed while reading; retry the operation")]
    Changed,
    #[error("paseo.json must be a regular file of at most {LARGEST} bytes")]
    NotAdmitted,
    #[error(transparent)]
    NotJson(#[from] serde_json::Error),
    #[error(transparent)]
    System(#[from] io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("the file is not as the client knows it")]
    Stale(Option<Revision>),
    #[error("the settings are too large")]
    TooLarge,
    #[error(transparent)]
    System(#[from] io::Error),
}

pub fn path(root: &str) -> PathBuf {
    Path::new(root).join(NAME)
}

fn unless_missing(looked: io::Result<Metadata>) -> io::Result<Option<Metadata>> {
    match looked {
        Ok(about) => Ok(Some(about)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn is_admitted(about: &Metadata) -> bool {
    about.is_file() && about.size() <= LARGEST as u64
}

fn inspect(root: &str) -> io::Result<(Print, Option<Metadata>)> {
    let path = path(root);
    let itself = unless_missing(fs::symlink_metadata(&path))?;
    let is_link = itself.as_ref().is_some_and(Metadata::is_symlink);
    let file = match is_link {
        true => unless_missing(fs::metadata(&path))?,
        false => itself,
    };
    let print = Print {
        is_link,
        file: file.as_ref().map(Stamp::from),
    };
    Ok((print, file))
}

pub fn look(root: &str) -> io::Result<Print> {
    Ok(inspect(root)?.0)
}

/// What the file holds, if it is still the one with this print. `null` if there is none.
pub fn read(root: &str, print: Print) -> Result<Value, ReadError> {
    if print.file.is_none() {
        return Ok(Value::Null);
    }
    // Somebody can put a pipe there in the meantime. Opening that must not wait for a writer.
    let flags = OFlags::NONBLOCK.bits().cast_signed();
    let opened = File::options()
        .read(true)
        .custom_flags(flags)
        .open(path(root));
    let file = opened.map_err(|error| match error.kind() {
        ErrorKind::NotFound => ReadError::Changed,
        _ => error.into(),
    })?;
    let about = file.metadata()?;
    let is_same = |about: &Metadata| Some(Stamp::from(about)) == print.file;
    if !is_same(&about) {
        return Err(ReadError::Changed);
    }
    if !is_admitted(&about) {
        return Err(ReadError::NotAdmitted);
    }
    let mut bytes = vec![];
    (&file).take(LARGEST as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > LARGEST || !is_same(&file.metadata()?) {
        return Err(ReadError::Changed);
    }
    let text = String::from_utf8_lossy(&bytes);
    Ok(serde_json::from_str(text.trim_start_matches('\u{feff}'))?)
}

/// Replaces the file in one step, if it is still as the client knows it.
pub fn write(root: &str, config: &Value, known: Option<Revision>) -> Result<Print, WriteError> {
    let text = format!("{config:#}\n");
    if text.len() > LARGEST {
        return Err(WriteError::TooLarge);
    }
    let own = std::process::id();
    let draft = format!(".{NAME}.{own}.{}.tmp", uuid::Uuid::new_v4());
    let draft = Path::new(root).join(draft);
    let written = replace(root, &draft, &text, known);
    if written.is_err() {
        // It may not be there at all.
        let _ = fs::remove_file(&draft);
    }
    written
}

fn replace(
    root: &str,
    draft: &Path,
    text: &str,
    known: Option<Revision>,
) -> Result<Print, WriteError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(draft)?;
    file.write_all(text.as_bytes())?;
    let (now, about) = inspect(root)?;
    if about.is_some_and(|about| !is_admitted(&about)) {
        return Err(io::Error::from(ErrorKind::InvalidData).into());
    }
    if now.revision() != known {
        return Err(WriteError::Stale(now.revision()));
    }
    fs::rename(draft, path(root))?;
    // The rename can have changed the file's time stamps, but not what is in it.
    Ok(Print {
        is_link: false,
        file: Some(Stamp::from(&file.metadata()?)),
    })
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use serde_json::json;

    use super::*;
    use crate::adapters::files::TestFolder;

    fn now(root: &str) -> Result<Value, ReadError> {
        read(root, look(root).unwrap())
    }

    #[test]
    fn reads_only_small_files() {
        let folder = TestFolder::new();
        let root = folder.0.to_str().unwrap();
        assert_eq!(now(root).unwrap(), Value::Null);
        fs::write(path(root), "\u{feff}{\"a\":1}").unwrap();
        assert_eq!(now(root).unwrap(), json!({"a":1}));
        fs::write(path(root), "{").unwrap();
        assert!(matches!(now(root), Err(ReadError::NotJson(_))));
        fs::write(path(root), " ".repeat(LARGEST + 1)).unwrap();
        assert!(matches!(now(root), Err(ReadError::NotAdmitted)));
        fs::remove_file(path(root)).unwrap();
        fs::create_dir(path(root)).unwrap();
        assert!(matches!(now(root), Err(ReadError::NotAdmitted)));
    }

    #[test]
    fn a_print_is_for_one_version() {
        let folder = TestFolder::new();
        let root = folder.0.to_str().unwrap();
        fs::write(path(root), "{}").unwrap();
        let first = look(root).unwrap();
        fs::write(path(root), "[1]").unwrap();
        assert_ne!(look(root).unwrap(), first);
        assert!(matches!(read(root, first), Err(ReadError::Changed)));
        let elsewhere = folder.0.join("elsewhere");
        fs::rename(path(root), &elsewhere).unwrap();
        let gone = look(root).unwrap();
        assert_eq!(gone.revision(), None);
        symlink(&elsewhere, path(root)).unwrap();
        assert_eq!(now(root).unwrap(), json!([1]));
        fs::remove_file(elsewhere).unwrap();
        assert_ne!(look(root).unwrap(), gone);
        assert_eq!(now(root).unwrap(), Value::Null);
    }

    #[test]
    fn writes_only_over_what_the_client_knows() {
        let folder = TestFolder::new();
        let root = folder.0.to_str().unwrap();
        let first = write(root, &json!({"a":1}), None).unwrap().revision();
        assert_eq!(first, look(root).unwrap().revision());
        let text = fs::read_to_string(path(root)).unwrap();
        assert_eq!(text, "{\n  \"a\": 1\n}\n");
        let stale = write(root, &json!({}), None);
        assert!(matches!(stale, Err(WriteError::Stale(now)) if now == first));
        write(root, &json!({}), first).unwrap();
        let large = json!(" ".repeat(LARGEST));
        assert!(matches!(
            write(root, &large, first),
            Err(WriteError::TooLarge)
        ));
        assert_eq!(fs::read_dir(root).unwrap().count(), 1, "no drafts stay");
        let missing = folder.0.join("missing");
        let nowhere = write(missing.to_str().unwrap(), &json!({}), None);
        assert!(matches!(nowhere, Err(WriteError::System(_))));
    }
}
