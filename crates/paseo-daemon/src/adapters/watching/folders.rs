//! Watches every folder on its own, for systems that cannot watch a folder with everything in it.
//! Ignored folders cost nothing then.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use super::follower::Follower;
use super::{ChangeKind, Shared, WatchError, failed, is_missing, only_updates};

/// The system allows only so many, for all programs of a user together.
pub const LIMIT: usize = 5_000;
/// A folder often gets its files right after it was made.
const SOON: Duration = Duration::from_millis(50);
/// How often a folder is looked at again that was replaced in the meantime.
const TRIES: usize = 3;

/// What stays the same if a folder is renamed.
type Identity = (u64, u64);

pub struct Folders {
    shared: Arc<Shared>,
    watcher: RecommendedWatcher,
    limit: usize,
    watched: HashMap<PathBuf, Identity>,
    /// To be looked at again.
    pending: HashSet<PathBuf>,
    due: Option<Instant>,
}

impl Folders {
    pub fn new(shared: Arc<Shared>, watcher: RecommendedWatcher, limit: usize) -> Self {
        Self {
            shared,
            watcher,
            limit,
            watched: HashMap::new(),
            pending: HashSet::new(),
            due: None,
        }
    }

    fn look_again(&mut self, path: PathBuf) {
        self.pending.insert(path);
        self.due.get_or_insert_with(|| Instant::now() + SOON);
    }

    /// `None` if there is no such folder. The watched folder itself has to be there.
    fn identity(&self, folder: &Path) -> Result<Option<Identity>, WatchError> {
        match fs::metadata(folder) {
            Ok(about) if about.is_dir() => Ok(Some((about.dev(), about.ino()))),
            Ok(_) => Ok(None),
            Err(error) if is_missing(&error) && folder != self.shared.root => Ok(None),
            Err(error) => Err(failed(&error)),
        }
    }

    fn forget(&mut self, folder: &Path) {
        if self.watched.remove(folder).is_some() {
            // The system stops by itself if the folder is gone.
            let _ = self.watcher.unwatch(folder);
        }
    }

    /// Watches a folder. Says whether it is new, or `None` if it went away. The system follows a
    /// folder and not its path, so the folder has to be the same one before and after.
    fn attend(&mut self, folder: &Path) -> Result<Option<bool>, WatchError> {
        for _ in 0..TRIES {
            // If it was watched, the scan finds that it is gone.
            let Some(identity) = self.identity(folder)? else {
                return Ok(None);
            };
            if self.watched.get(folder) == Some(&identity) {
                return Ok(Some(false));
            }
            self.forget(folder);
            if self.watched.len() >= self.limit {
                return Err(self.too_many());
            }
            if let Err(error) = self.watcher.watch(folder, RecursiveMode::NonRecursive) {
                if self.identity(folder)?.is_none() {
                    return Ok(None);
                }
                return Err(failed(&error));
            }
            self.watched.insert(folder.into(), identity);
            if self.identity(folder)? == Some(identity) {
                return Ok(Some(true));
            }
        }
        self.forget(folder);
        self.look_again(folder.into());
        Ok(None)
    }

    fn too_many(&self) -> WatchError {
        let (limit, root) = (self.limit, self.shared.root.display());
        WatchError::Failed(format!(
            "Recursive file observation exceeded {limit} directories under {root}"
        ))
    }

    /// Watches everything from this folder on, and nothing that is gone. If it is not the first look,
    /// files in new folders are new too.
    fn scan(&mut self, from: &Path, first: bool) -> Result<(), WatchError> {
        let mut found = HashSet::new();
        let mut left = vec![from.to_path_buf()];
        while let Some(folder) = left.pop() {
            if self.shared.is_over() {
                return Ok(());
            }
            if self.shared.ignores(&folder) {
                continue;
            }
            // It is watched before it is read, so that nothing is missed in between.
            let Some(is_new) = self.attend(&folder)? else {
                continue;
            };
            let entries = match fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) if is_missing(&error) && folder != self.shared.root => {
                    if is_new {
                        self.forget(&folder);
                    }
                    continue;
                }
                Err(error) => return Err(failed(&error)),
            };
            for entry in entries {
                let Ok(entry) = entry else { continue };
                let path = entry.path();
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    left.push(path);
                } else if is_new && !first {
                    self.shared.add(&path, ChangeKind::Created);
                }
            }
            found.insert(folder);
        }
        let gone = self.watched.keys();
        let gone = gone.filter(|folder| folder.starts_with(from) && !found.contains(*folder));
        for folder in gone.cloned().collect::<Vec<_>>() {
            self.forget(&folder);
            // Nothing is told about folders that are only ignored.
            self.shared.add(&folder, ChangeKind::Deleted);
        }
        Ok(())
    }
}

impl Follower for Folders {
    fn look(&mut self, first: bool) -> Result<(), WatchError> {
        self.pending.clear();
        self.due = None;
        let root = self.shared.root.clone();
        self.scan(&root, first)
    }

    fn take(&mut self, event: notify::Event) -> Result<(), WatchError> {
        if event.need_rescan() || event.paths.is_empty() {
            self.shared.add(&self.shared.root, ChangeKind::Updated);
            self.look_again(self.shared.root.clone());
            return Ok(());
        }
        let only_updated = only_updates(event.kind);
        for path in event.paths {
            if self.shared.ignores(&path) {
                continue;
            }
            if only_updated {
                self.shared.add(&path, ChangeKind::Updated);
                continue;
            }
            let is_folder = self.shared.look_at(&path)?;
            let was_folder = self.watched.contains_key(&path);
            if matches!(event.kind, EventKind::Remove(_)) {
                // A new folder at this path can get the same identity, but it is not watched.
                self.forget(&path);
            }
            if is_folder == Some(true) || was_folder {
                self.look_again(path);
            }
        }
        Ok(())
    }

    fn due(&self) -> Option<Instant> {
        self.due
    }

    fn check(&mut self) -> Result<(), WatchError> {
        self.due = None;
        let mut pending: Vec<_> = self.pending.drain().collect();
        // A folder comes before what is in it.
        pending.sort();
        let mut done: Vec<PathBuf> = vec![];
        for folder in pending {
            if !done.iter().any(|above| folder.starts_with(above)) {
                self.scan(&folder, false)?;
                done.push(folder);
            }
        }
        Ok(())
    }
}
