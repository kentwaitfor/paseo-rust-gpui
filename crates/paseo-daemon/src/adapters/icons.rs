//! Finds the picture of a project in its folder, and keeps those that users chose.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::alphabet;
use base64::engine::GeneralPurpose;
use base64::engine::general_purpose::NO_PAD;
use paseo_core::icons::{self, DEPTH, Icon, LARGEST, PARTS, PASSED_OVER, USUAL, best_first};
use sha2::{Digest, Sha256};

use super::files::{private_folder, write_private};

const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    NO_PAD.with_decode_allow_trailing_bits(true),
);

/// Looks in a folder. `hidden` says which files and folders the client may not see.
pub fn find(folder: &Path, hidden: &dyn Fn(&Path) -> bool) -> Option<Icon> {
    let search = Search { hidden };
    if hidden(folder) {
        return None;
    }
    let in_parts = || {
        let parts = PARTS.iter().map(|name| folder.join(name));
        let parts = parts.filter(|part| search.is_folder(part));
        let mut parts =
            parts.flat_map(|part| names(&part).into_iter().map(move |name| part.join(name)));
        parts.find_map(|part| {
            let part = Some(part).filter(|part| search.is_folder(part))?;
            search
                .usual(&part)
                .or_else(|| search.here(&part, &names(&part)))
        })
    };
    let found = search.usual(folder).or_else(in_parts);
    found.or_else(|| search.here(folder, &names(folder)))
}

struct Search<'a> {
    hidden: &'a dyn Fn(&Path) -> bool,
}

impl Search<'_> {
    fn is_folder(&self, path: &Path) -> bool {
        fs::metadata(path).is_ok_and(|found| found.is_dir()) && !(self.hidden)(path)
    }

    fn usual(&self, base: &Path) -> Option<Icon> {
        let folders = USUAL.iter().map(|name| base.join(name));
        let mut folders = folders.filter(|folder| self.is_folder(folder));
        folders.find_map(|folder| self.below(&folder, DEPTH))
    }

    fn below(&self, folder: &Path, depth: usize) -> Option<Icon> {
        let names = names(folder);
        if let Some(icon) = self.here(folder, &names) {
            return Some(icon);
        }
        let depth = depth.checked_sub(1)?;
        let names = names.iter();
        let names = names.filter(|name| !PASSED_OVER.contains(&name.as_str()));
        let mut folders = names.map(|name| folder.join(name));
        folders.find_map(|folder| {
            let folder = Some(folder).filter(|folder| self.is_folder(folder))?;
            self.below(&folder, depth)
        })
    }

    fn here(&self, folder: &Path, names: &[String]) -> Option<Icon> {
        best_first(names).find_map(|name| {
            let path = folder.join(name);
            let about = fs::metadata(&path).ok()?;
            if !about.is_file() || about.len() > LARGEST as u64 || (self.hidden)(&path) {
                return None;
            }
            icons::found(&path, fs::read(&path).ok()?)
        })
    }
}

/// In the same order every time.
fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

/// The pictures that users chose.
pub struct Chosen {
    folder: PathBuf,
}

impl Chosen {
    pub fn new(home: &Path) -> Self {
        Self {
            folder: home.join("projects/icons"),
        }
    }

    fn path(&self, project: &str) -> PathBuf {
        let digest = Sha256::digest(project);
        let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        self.folder.join(digest).with_extension("bin")
    }

    pub fn read(&self, project: &str) -> io::Result<Vec<u8>> {
        fs::read(self.path(project))
    }

    pub fn write(&self, project: &str, icon: &Icon) -> io::Result<()> {
        private_folder(&self.folder)?;
        write_private(&self.path(project), &icon.bytes)
    }

    pub fn remove(&self, project: &str) -> io::Result<()> {
        match fs::remove_file(self.path(project)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// Reads base64 as Node.js does. It stops at the first `=`, and passes over what does not belong.
pub fn from_base64(text: &str) -> Vec<u8> {
    let letters = text.bytes().take_while(|letter| *letter != b'=');
    let mut letters: Vec<_> = letters
        .filter_map(|letter| match letter {
            b'-' => Some(b'+'),
            b'_' => Some(b'/'),
            b'+' | b'/' => Some(letter),
            _ => letter.is_ascii_alphanumeric().then_some(letter),
        })
        .collect();
    if letters.len() % 4 == 1 {
        letters.pop();
    }
    LENIENT.decode(letters).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn looks_in_the_usual_folders_then_in_parts_then_at_the_top() {
        let base = TestFolder::new();
        let write = |name: &str| {
            let path = base.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("<svg>{name}</svg>")).unwrap();
        };
        let found = || {
            let icon = find(&base.0, &|path| path.ends_with("hidden"));
            icon.map(|icon| String::from_utf8(icon.bytes).unwrap())
        };
        assert_eq!(found(), None);
        for name in [
            "deep/icon.svg",
            "public/src/icon.svg",
            "public/hidden/icon.svg",
            "public/a/b/c/icon.svg",
        ] {
            write(name);
            assert_eq!(found(), None, "{name}");
        }
        for name in [
            "icon.svg",
            "apps/web/logo.svg",
            "packages/b/icon.svg",
            "packages/a/icon.svg",
            "packages/a/img/icon.svg",
            "images/icon.svg",
            "public/a/b/icon.svg",
            "public/icon.svg",
            "public/favicon.svg",
        ] {
            write(name);
            assert_eq!(found(), Some(format!("<svg>{name}</svg>")));
        }
    }

    #[test]
    fn reads_base64_as_node_does() {
        for (text, bytes) in [
            ("aGVsbG8=", &b"hello"[..]),
            ("aGVsbG8", b"hello"),
            ("aGVs\nbG8", b"hello"),
            ("aGVsbG9", b"hello"),
            ("aGVs=bG8", b"hel"),
            ("-_-_", &[0xfb, 0xff, 0xbf]),
            ("a", b""),
            ("", b""),
        ] {
            assert_eq!(from_base64(text), bytes, "{text}");
        }
    }
}
