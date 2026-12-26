//! Where the app keeps things for its next start.

use std::collections::BTreeSet;
use std::rc::Rc;

use paseo_network::Shelf;
use paseo_ui::storage::Storage;

use crate::say;

#[cfg(target_family = "wasm")]
use std::{cell::RefCell, collections::BTreeMap};

/// The browser's database only answers later, so its pictures are here from the start.
#[cfg(target_family = "wasm")]
pub(crate) async fn storage() -> Rc<dyn Storage> {
    use paseo_network::Pictures;

    let failed = |error: &_| say(&format!("The browser does not keep a picture: {error}"));
    let (pictures, kept) = match Pictures::open(failed).await {
        Ok((pictures, kept)) => (Some(pictures), kept),
        Err(error) => {
            failed(&error);
            (None, BTreeMap::new())
        }
    };
    Rc::new(Browser {
        pictures,
        kept: kept.into(),
    })
}

/// Texts are in the page's own storage and pictures in its database, as Paseo does it.
#[cfg(target_family = "wasm")]
struct Browser {
    pictures: Option<paseo_network::Pictures>,
    kept: RefCell<BTreeMap<String, Vec<u8>>>,
}

#[cfg(target_family = "wasm")]
impl Browser {
    /// None if the browser forbids it, such as in a private window.
    fn page() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }
}

#[cfg(target_family = "wasm")]
impl Storage for Browser {
    fn read(&self, name: &str) -> Option<String> {
        Self::page()?.get_item(name).ok()?
    }

    fn write(&self, name: &str, text: &str) {
        let written = Self::page().is_some_and(|page| page.set_item(name, text).is_ok());
        if !written {
            say(&format!("The browser does not keep {name}."));
        }
    }

    fn read_bytes(&self, id: &str) -> Option<Vec<u8>> {
        self.kept.borrow().get(id).cloned()
    }

    fn write_bytes(&self, id: &str, bytes: &[u8]) {
        if let Some(pictures) = &self.pictures {
            pictures.write(id, bytes);
            self.kept.borrow_mut().insert(id.into(), bytes.into());
        }
    }

    fn keep_bytes(&self, ids: &BTreeSet<&str>) {
        if let Some(pictures) = &self.pictures {
            pictures.keep(ids);
            self.kept.borrow_mut().retain(|id, _| ids.contains(&**id));
        }
    }
}

/// Keeps what the daemons told, so that it is there before they answer the next time.
#[cfg(target_family = "wasm")]
pub(crate) fn shelf(hosts: impl IntoIterator<Item = String>) -> Option<Shelf> {
    Some(Shelf::in_browser(hosts))
}

#[cfg(not(target_family = "wasm"))]
#[cfg(target_os = "linux")]
pub(crate) use files::folder;
#[cfg(not(target_family = "wasm"))]
pub(crate) use files::{shelf, storage};

#[cfg(not(target_family = "wasm"))]
mod files {
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::{env, fs, io};

    use paseo_ui::storage::Memory;

    use super::{BTreeSet, Rc, Shelf, Storage, say};

    /// Beside the lists of the app, but in a form of its own, because it is large and changes often.
    const KEPT: &str = "daemons.db";

    /// Beside other apps' files, and never in Paseo's folder. `PASEO_APP_DATA` names another
    /// folder, for tests.
    pub(crate) fn storage() -> Rc<dyn Storage> {
        folder().map_or_else(
            || {
                say("There is no home folder, so nothing is kept.");
                Rc::new(Memory::default()) as Rc<dyn Storage>
            },
            |folder| Rc::new(Files { folder }),
        )
    }

    /// Keeps what the daemons told, so that it is there before they answer the next time.
    pub(crate) fn shelf(hosts: impl IntoIterator<Item = String>) -> Option<Shelf> {
        let folder = folder()?;
        let shelf =
            fs::create_dir_all(&folder).and_then(|()| Shelf::in_file(folder.join(KEPT), hosts));
        if let Err(error) = &shelf {
            say(&format!("Can't keep what the daemons told: {error}"));
        }
        shelf.ok()
    }

    pub(crate) fn folder() -> Option<PathBuf> {
        let set = |name| env::var_os(name).filter(|value| !value.is_empty());
        if let Some(folder) = set("PASEO_APP_DATA") {
            return Some(folder.into());
        }
        let home = || set("HOME").map(PathBuf::from);
        let apps = if cfg!(target_vendor = "apple") {
            home()?.join("Library/Application Support")
        } else {
            set("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .filter(|folder| folder.is_absolute())
                .or_else(|| Some(home()?.join(".config")))?
        };
        Some(apps.join("paseo-rust"))
    }

    /// One file for each name, and one for each picture in a folder of their own.
    struct Files {
        folder: PathBuf,
    }

    impl Files {
        fn file(&self, name: &str) -> PathBuf {
            self.folder.join(format!("{name}.json"))
        }

        fn pictures(&self) -> PathBuf {
            self.folder.join("attachments")
        }

        /// `None` if the ID could lead to another folder.
        fn picture(&self, id: &str) -> Option<PathBuf> {
            let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "_-".contains(letter);
            let is_name = !id.is_empty() && id.chars().all(is_plain);
            is_name.then(|| self.pictures().join(id))
        }

        /// Whoever reads it at the same time sees the old content or the new one, but no half.
        fn replace(file: &Path, content: &[u8]) -> io::Result<()> {
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder)?;
            }
            let new = file.with_extension(format!("{}.new", std::process::id()));
            // One that was left over could still have other rights.
            match fs::remove_file(&new) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
            // Passwords can be in it, so nobody else may read it, from the start.
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            options.open(&new)?.write_all(content)?;
            fs::rename(new, file)
        }
    }

    impl Storage for Files {
        fn read(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.file(name)).ok()
        }

        fn write(&self, name: &str, text: &str) {
            if let Err(error) = Self::replace(&self.file(name), text.as_bytes()) {
                say(&format!("Can't keep {name}: {error}"));
            }
        }

        fn read_bytes(&self, id: &str) -> Option<Vec<u8>> {
            fs::read(self.picture(id)?).ok()
        }

        fn write_bytes(&self, id: &str, bytes: &[u8]) {
            let kept = self
                .picture(id)
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidFilename))
                .and_then(|file| Self::replace(&file, bytes));
            if let Err(error) = kept {
                say(&format!("Can't keep a picture: {error}"));
            }
        }

        fn keep_bytes(&self, ids: &BTreeSet<&str>) {
            // Without the folder, there is none.
            let files = fs::read_dir(self.pictures()).into_iter().flatten();
            for file in files.flatten() {
                let is_wanted = file.file_name().to_str().is_some_and(|id| ids.contains(id));
                if !is_wanted && let Err(error) = fs::remove_file(file.path()) {
                    say(&format!("Can't remove a picture: {error}"));
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn it_finds_what_it_kept() {
            let folder = env::temp_dir().join(format!("paseo-app-{}", std::process::id()));
            let files = Files {
                folder: folder.join("new"),
            };
            assert_eq!(files.read("panel-state"), None);
            files.write("panel-state", "one");
            files.write("panel-state", "two");
            assert_eq!(files.read("panel-state").as_deref(), Some("two"));
            assert_eq!(fs::read_dir(&files.folder).unwrap().count(), 1);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;

                let file = fs::metadata(files.file("panel-state")).unwrap();
                assert_eq!(file.permissions().mode() & 0o777, 0o600);
            }
            fs::remove_dir_all(folder).unwrap();
        }

        #[test]
        fn it_keeps_the_pictures_that_are_wanted() {
            let folder = env::temp_dir().join(format!("paseo-app-pictures-{}", std::process::id()));
            let files = Files {
                folder: folder.clone(),
            };
            files.keep_bytes(&BTreeSet::new());
            files.write("drafts", "text");
            files.write_bytes("att_1", &[0, 255]);
            files.write_bytes("att_2", &[2]);
            files.write_bytes("../drafts", &[3]);
            assert_eq!(files.read_bytes("att_1"), Some(vec![0, 255]));
            assert_eq!(files.read_bytes("../drafts.json"), None);
            files.keep_bytes(&BTreeSet::from(["att_2"]));
            assert_eq!(files.read_bytes("att_1"), None);
            assert_eq!(files.read_bytes("att_2"), Some(vec![2]));
            assert_eq!(files.read("drafts").as_deref(), Some("text"));
            fs::remove_dir_all(folder).unwrap();
        }
    }
}
