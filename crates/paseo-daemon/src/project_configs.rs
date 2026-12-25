//! The `paseo.json` of every project that somebody works in: read once for each version of it, and
//! written in turns.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use indexmap::IndexMap;
use paseo_core::project_config::{Checked, check};
use serde_json::Value;
use tokio::sync::{Mutex as Turn, OwnedMutexGuard, Semaphore};

use crate::adapters::files;
use crate::adapters::project_files::{self, Print, ReadError, Revision, WriteError};
use crate::updates::{Update, Updates};

/// How long anybody waits for the disk.
const PATIENCE: Duration = Duration::from_secs(5);
/// How many folders wait for the disk at the same time. One on a network that is gone keeps its
/// place until the system gives up, and must not hold up the rest of the daemon.
const AT_ONCE: usize = 2;
/// How many projects are remembered.
const MOST: usize = 1024;
/// How often a file is read again that somebody is writing.
const TRIES: usize = 3;

/// What one version of the file says.
#[derive(Debug, Clone)]
struct Version {
    print: Print,
    /// `None` without a file. An error says why the file is no use.
    config: Result<Option<Arc<Checked>>, Arc<str>>,
}

impl Version {
    /// Whether clients see no difference.
    fn is_like(&self, other: &Self) -> bool {
        match (&self.config, &other.config) {
            (Ok(Some(one)), Ok(Some(other))) => {
                one.to_use == other.to_use && one.to_edit.is_some() == other.to_edit.is_some()
            }
            (Ok(one), Ok(other)) => one.is_none() && other.is_none(),
            (Err(one), Err(other)) => one == other,
            _ => false,
        }
    }

    fn to_use(&self) -> Result<Value, Arc<str>> {
        let config = self.config.clone()?;
        Ok(config.map_or(Value::Null, |config| config.to_use.clone()))
    }
}

/// The settings of a project as the user edits them, and which version they are.
pub type Edited = (Value, Revision);

/// Saving a part of the file would lose what is wrong in it.
#[derive(Debug, PartialEq, Eq)]
pub struct Invalid;

#[derive(Debug, PartialEq)]
pub enum NotSaved {
    Invalid,
    /// Somebody else changed the file.
    Stale(Option<Revision>),
    Failed,
}

struct Shared {
    updates: Arc<Updates>,
    /// By folder, the one that was used last at the end.
    known: Mutex<IndexMap<String, Version>>,
}

pub struct ProjectConfigs {
    shared: Arc<Shared>,
    /// One after the other works on a folder.
    turns: Mutex<HashMap<String, Arc<Turn<()>>>>,
    disk: Arc<Semaphore>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is a single step, so what is inside is whole after a panic.
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// Remembers a version and tells clients about it. If nobody asked for the file before, there is
    /// only something to tell if it `is_new`.
    fn remember(&self, root: &str, version: &Version, is_new: bool) {
        let before = {
            let mut known = lock(&self.known);
            let before = known.shift_remove(root);
            known.insert(root.to_owned(), version.clone());
            if known.len() > MOST {
                known.shift_remove_index(0);
            }
            before
        };
        if before.map_or(is_new, |before| !before.is_like(version)) {
            self.updates.publish(Update::ProjectConfig(root.to_owned()));
        }
    }

    fn read(&self, root: &str) -> Result<Version, ReadError> {
        let mut tries = 1;
        loop {
            match self.read_once(root) {
                Err(ReadError::Changed) if tries < TRIES => tries += 1,
                read => return read,
            }
        }
    }

    fn read_once(&self, root: &str) -> Result<Version, ReadError> {
        let print = project_files::look(root)?;
        let known = lock(&self.known).get(root).cloned();
        let version = match known.filter(|known| known.print == print) {
            Some(known) => known,
            None => Version {
                print,
                config: match project_files::read(root, print) {
                    Ok(Value::Null) => Ok(None),
                    Ok(file) => Ok(Some(Arc::new(check(file)))),
                    Err(error @ (ReadError::NotAdmitted | ReadError::NotJson(_))) => {
                        Err(error.to_string().into())
                    }
                    Err(error) => return Err(error),
                },
            },
        };
        self.remember(root, &version, false);
        Ok(version)
    }

    fn write(&self, root: &str, file: Value, known: Option<Revision>) -> Result<Edited, NotSaved> {
        let checked = check(file);
        let Some(to_edit) = checked.to_edit.clone() else {
            return Err(NotSaved::Invalid);
        };
        let written = project_files::write(root, &to_edit, known);
        let print = written.map_err(|error| match error {
            WriteError::Stale(now) => NotSaved::Stale(now),
            WriteError::TooLarge => NotSaved::Invalid,
            WriteError::System(error) => {
                tracing::warn!(%error, root, "cannot save paseo.json");
                NotSaved::Failed
            }
        })?;
        let version = Version {
            print,
            config: Ok(Some(Arc::new(checked))),
        };
        self.remember(root, &version, true);
        let revision = print.revision().ok_or(NotSaved::Failed)?;
        Ok((to_edit, revision))
    }
}

impl ProjectConfigs {
    pub fn new(updates: Arc<Updates>) -> Self {
        Self {
            shared: Arc::new(Shared {
                updates,
                known: Mutex::default(),
            }),
            turns: Mutex::default(),
            disk: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }

    /// What Paseo uses of the file. `null` without a file, and if the file is no use.
    pub async fn shown(&self, root: &str) -> Value {
        let version = match self.look(root).await {
            Ok(version) => Ok(version),
            // Better the one from before than none.
            Err(error) => {
                let known = lock(&self.shared.known).get(root).cloned();
                known.ok_or_else(|| Arc::<str>::from(error))
            }
        };
        version
            .and_then(|version| version.to_use())
            .unwrap_or_else(|error| {
                tracing::warn!(%error, root, "cannot read paseo.json, so there are no scripts");
                Value::Null
            })
    }

    /// The same, but never from before, and with the reason if it is no use.
    pub async fn now(&self, root: &str) -> Result<Value, String> {
        let config = match self.look(root).await {
            Ok(version) => version.to_use().map_err(|error| error.to_string()),
            Err(error) => Err(error),
        };
        config.map_err(|error| {
            let path = project_files::path(root);
            format!("Failed to parse paseo.json at {}: {error}", path.display())
        })
    }

    /// `None` without a file.
    pub async fn to_edit(&self, root: &str) -> Result<Option<Edited>, Invalid> {
        let version = self.look(root).await.map_err(|_| Invalid)?;
        let Some(config) = version.config.map_err(|_| Invalid)? else {
            return Ok(None);
        };
        let config = config.to_edit.clone().ok_or(Invalid)?;
        Ok(version.print.revision().map(|revision| (config, revision)))
    }

    /// Saves a project's settings, if the file is still the version that the client `knows`.
    pub async fn save(
        &self,
        root: &str,
        config: Value,
        knows: Option<Revision>,
    ) -> Result<Edited, NotSaved> {
        let turn = self.turn(root).lock_owned().await;
        self.on_disk(root, turn, move |shared, root| {
            shared.write(root, config, knows)
        })
        .await
        .unwrap_or(Err(NotSaved::Failed))
    }

    /// The path of a folder with every link followed. `None` if that cannot be found out.
    pub async fn real_root(&self, root: &str) -> Option<String> {
        let turn = self.turn(root).lock_owned().await;
        let real = self.on_disk(root, turn, |_, root| files::real_path(root));
        tokio::time::timeout(PATIENCE, real).await.ok()?
    }

    /// Reads the files again of those folders that somebody has asked for before, so that clients
    /// hear about changes.
    pub async fn follow(&self, roots: impl IntoIterator<Item = &str>) {
        for root in roots {
            if !lock(&self.shared.known).contains_key(root) {
                continue;
            }
            // Somebody else is at it already, or waits for a folder that is gone.
            let Ok(turn) = self.turn(root).try_lock_owned() else {
                continue;
            };
            let read = self.on_disk(root, turn, |shared, root| shared.read(root).map(drop));
            if let Ok(Some(Err(error))) = tokio::time::timeout(PATIENCE, read).await {
                tracing::debug!(%error, root, "cannot look at paseo.json");
            }
        }
    }

    async fn look(&self, root: &str) -> Result<Version, String> {
        let read = async {
            let turn = self.turn(root).lock_owned().await;
            self.on_disk(root, turn, |shared, root| shared.read(root))
                .await
        };
        match tokio::time::timeout(PATIENCE, read).await {
            Ok(Some(Ok(version))) => Ok(version),
            Ok(Some(Err(error))) => Err(error.to_string()),
            Ok(None) | Err(_) => Err("Project config unavailable".into()),
        }
    }

    fn turn(&self, root: &str) -> Arc<Turn<()>> {
        let mut turns = lock(&self.turns);
        turns.retain(|_, turn| Arc::strong_count(turn) > 1);
        Arc::clone(turns.entry(root.to_owned()).or_default())
    }

    /// The work goes on if nobody waits for it any more. `None` if it broke.
    async fn on_disk<T: Send + 'static>(
        &self,
        root: &str,
        turn: OwnedMutexGuard<()>,
        work: impl FnOnce(&Shared, &str) -> T + Send + 'static,
    ) -> Option<T> {
        let place = Arc::clone(&self.disk).acquire_owned().await.ok()?;
        let (shared, root) = (Arc::clone(&self.shared), root.to_owned());
        let work = tokio::task::spawn_blocking(move || {
            let done = work(&shared, &root);
            drop((place, turn));
            done
        });
        work.await.ok()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;
    use crate::adapters::files::TestFolder;

    struct Setup {
        folder: TestFolder,
        configs: ProjectConfigs,
        heard: tokio::sync::mpsc::UnboundedReceiver<Update>,
    }

    impl Setup {
        fn new() -> Self {
            let updates = Arc::new(Updates::default());
            let (sender, heard) = tokio::sync::mpsc::unbounded_channel();
            updates.listen(move |update| sender.send(Update::clone(update)).is_ok());
            Self {
                folder: TestFolder::new(),
                configs: ProjectConfigs::new(updates),
                heard,
            }
        }

        fn root(&self) -> String {
            self.folder.0.to_str().unwrap().to_owned()
        }

        fn write(&self, text: &str) {
            fs::write(self.folder.0.join("paseo.json"), text).unwrap();
        }

        fn is_told(&mut self) -> bool {
            let told = self.heard.try_recv();
            if let Ok(update) = &told {
                assert_eq!(*update, Update::ProjectConfig(self.root()));
            }
            told.is_ok()
        }
    }

    #[tokio::test]
    async fn tells_about_changes_that_matter() {
        let mut setup = Setup::new();
        let root = setup.root();
        setup.write("{\"scripts\":{}}");
        // Nobody has asked for it.
        setup.configs.follow([root.as_str()]).await;
        assert!(!setup.is_told());
        assert_eq!(setup.configs.shown(&root).await, json!({"scripts":{}}));
        assert!(!setup.is_told());
        for (text, expected) in [
            ("{ \"scripts\": {} }", false),
            ("{\"scripts\":{\"a\":{\"command\":\"b\"}}}", true),
            ("{", true),
            ("{}", true),
        ] {
            setup.write(text);
            setup.configs.follow([root.as_str()]).await;
            assert_eq!(setup.is_told(), expected, "{text}");
        }
        fs::remove_file(setup.folder.0.join("paseo.json")).unwrap();
        assert_eq!(setup.configs.shown(&root).await, Value::Null);
        assert!(setup.is_told());
    }

    #[tokio::test]
    async fn a_wrong_part_is_left_out_but_cannot_be_edited() {
        let setup = Setup::new();
        let root = setup.root();
        assert_eq!(setup.configs.to_edit(&root).await, Ok(None));
        setup.write("{\"scripts\":7}");
        assert_eq!(setup.configs.to_edit(&root).await, Err(Invalid));
        assert_eq!(setup.configs.now(&root).await, Ok(json!({"scripts":{}})));
        setup.write("{");
        let error = setup.configs.now(&root).await.unwrap_err();
        let start = format!("Failed to parse paseo.json at {root}/paseo.json: ");
        assert!(error.starts_with(&start), "{error}");
        assert_eq!(setup.configs.shown(&root).await, Value::Null);
    }

    #[tokio::test]
    async fn saves_for_the_client_that_knows_the_file() {
        let mut setup = Setup::new();
        let root = setup.root();
        let config = json!({"scripts":{"a":{"command":"b"}}});
        let saved = setup.configs.save(&root, config.clone(), None).await;
        let (edited, revision) = saved.unwrap();
        assert_eq!(edited, config);
        assert!(setup.is_told());
        let again = setup.configs.to_edit(&root).await;
        assert_eq!(again, Ok(Some((config, revision))));
        assert!(!setup.is_told());
        let stale = setup.configs.save(&root, json!({}), None).await;
        assert_eq!(stale, Err(NotSaved::Stale(Some(revision))));
        let wrong = json!({"scripts":[]});
        let wrong = setup.configs.save(&root, wrong, Some(revision)).await;
        assert_eq!(wrong, Err(NotSaved::Invalid));
        let nowhere = setup.configs.save("/nowhere/at/all", json!({}), None).await;
        assert_eq!(nowhere, Err(NotSaved::Failed));
        assert!(!setup.is_told());
    }

    #[tokio::test]
    async fn nobody_waits_long_for_a_folder_that_is_gone() {
        let setup = Setup::new();
        let root = setup.root();
        setup.write("{}");
        setup.configs.shown(&root).await;
        let _stuck = setup.configs.turn(&root).lock_owned().await;
        tokio::time::pause();
        assert_eq!(setup.configs.shown(&root).await, json!({}));
        assert!(setup.configs.now(&root).await.is_err());
        setup.configs.follow([root.as_str()]).await;
    }
}
