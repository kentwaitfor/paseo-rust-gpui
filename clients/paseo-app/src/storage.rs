//! Where the app keeps things for its next start.

use std::rc::Rc;

use paseo_ui::storage::Storage;

use crate::say;

#[cfg(target_family = "wasm")]
pub(crate) fn storage() -> Rc<dyn Storage> {
    Rc::new(Browser)
}

/// In the page's own storage, as Paseo does it.
#[cfg(target_family = "wasm")]
struct Browser;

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
}

#[cfg(not(target_family = "wasm"))]
pub(crate) use files::storage;

#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
pub(crate) use files::folder;

#[cfg(not(target_family = "wasm"))]
mod files {
    use std::io::Write;
    use std::path::PathBuf;
    use std::{env, fs, io};

    use paseo_ui::storage::Memory;

    use super::{Rc, Storage, say};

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

    /// One file for each name.
    struct Files {
        folder: PathBuf,
    }

    impl Files {
        fn file(&self, name: &str) -> PathBuf {
            self.folder.join(format!("{name}.json"))
        }

        /// Whoever reads it at the same time sees the old text or the new one, but no half.
        fn replace(&self, name: &str, text: &str) -> io::Result<()> {
            fs::create_dir_all(&self.folder)?;
            let new = self
                .folder
                .join(format!("{name}.{}.new", std::process::id()));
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
            options.open(&new)?.write_all(text.as_bytes())?;
            fs::rename(new, self.file(name))
        }
    }

    impl Storage for Files {
        fn read(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.file(name)).ok()
        }

        fn write(&self, name: &str, text: &str) {
            if let Err(error) = self.replace(name, text) {
                say(&format!("Can't keep {name}: {error}"));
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
    }
}
