//! Watches every folder on its own, for systems that cannot watch a folder with everything in it.
//! Ignored folders cost nothing then.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use notify::{ErrorKind, EventKind};

use super::follower::Follower;
use super::together::{Identity, Member};
use super::{ChangeKind, Shared, WatchError, failed, is_missing, only_updates};

/// The system allows only so many, for all programs of a user together.
pub const LIMIT: usize = 5_000;
/// A folder often gets its files right after it was made.
const SOON: Duration = Duration::from_millis(50);
/// How often a folder is looked at again that was replaced in the meantime.
const TRIES: usize = 3;

/// Whether the system starts all over when a folder is added or left out. For a while, it then tells
/// late or not at all what happens, in every folder.
const STARTS_OVER: bool = cfg!(target_os = "macos");

/// How long after such a start something can be missing.
const UNSURE: Duration = Duration::from_secs(4);

/// When a file was last changed in any way. `None` if it is gone.
type Changed = Option<(i64, i64)>;

fn changed(file: &Path) -> Changed {
    let about = fs::symlink_metadata(file).ok()?;
    Some((about.ctime(), about.ctime_nsec()))
}

/// Whether the system found no folder to watch.
fn was_missing(error: &notify::Error) -> bool {
    match &error.kind {
        ErrorKind::PathNotFound => true,
        ErrorKind::Io(error) => is_missing(error),
        _ => false,
    }
}

pub struct Folders {
    shared: Arc<Shared>,
    watcher: Member,
    limit: usize,
    watched: HashMap<PathBuf, Identity>,
    /// The folders that were made since the first look, with the files in them as they were told.
    /// Only kept if the system starts over.
    made: HashMap<PathBuf, HashMap<OsString, Changed>>,
    /// When the system last started over. `None` if nothing can be missing.
    started_over: Option<Instant>,
    /// To be looked at again.
    pending: HashSet<PathBuf>,
    due: Option<Instant>,
}

impl Folders {
    pub fn new(shared: Arc<Shared>, watcher: Member, limit: usize) -> Self {
        Self {
            shared,
            watcher,
            limit,
            watched: HashMap::new(),
            made: HashMap::new(),
            started_over: None,
            pending: HashSet::new(),
            due: None,
        }
    }

    fn look_again(&mut self, path: PathBuf) {
        self.look_in(path, SOON);
    }

    fn look_in(&mut self, path: PathBuf, wait: Duration) {
        self.pending.insert(path);
        let due = Instant::now() + wait;
        self.due = Some(self.due.map_or(due, |before| before.min(due)));
    }

    fn has_started_over(&mut self) {
        self.started_over = STARTS_OVER.then(Instant::now);
    }

    /// Remembers how a file is now, if its folder was made since the first look. Returns how it was told before.
    fn remember(&mut self, file: &Path) -> Option<Option<Changed>> {
        let told = self.made.get_mut(file.parent()?)?;
        Some(told.insert(file.file_name()?.to_owned(), changed(file)))
    }

    /// Whether nobody was told of this file yet.
    fn is_missed(&mut self, file: &Path) -> bool {
        self.remember(file) == Some(None)
    }

    /// Whether an event is late, and a look at the folder has told the same already.
    fn is_late(&mut self, file: &Path) -> bool {
        let before = self.remember(file).flatten();
        before.is_some_and(|before| before.is_some() && before == changed(file))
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
        self.made.remove(folder);
        if self.watched.remove(folder).is_some() {
            self.has_started_over();
            self.watcher.unwatch(folder);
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
            self.has_started_over();
            if let Err(error) = self.watcher.watch(folder, identity) {
                if self.identity(folder)?.is_none() {
                    return Ok(None);
                }
                if was_missing(&error) {
                    // It is there again.
                    continue;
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
    /// files in new folders are new too, and so are those that were missed in there.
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
            if is_new && !first && STARTS_OVER {
                self.made.insert(folder.clone(), HashMap::new());
            }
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
                    if self.shared.ignores(&path) {
                        continue;
                    }
                    left.push(path);
                    // Too many are not watched one by one before that is known. Later, some of these
                    // are watched already.
                    if first && self.watched.len() + left.len() > self.limit {
                        return Err(self.too_many());
                    }
                } else if !first && (self.is_missed(&path) || is_new) {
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

    /// Looks at everything again if the system started over, and waits longer each time.
    fn look_for_missed(&mut self) {
        let Some(since) = self.started_over.map(|start| start.elapsed()) else {
            return;
        };
        if since < UNSURE {
            self.look_in(self.shared.root.clone(), since.max(SOON));
        } else {
            self.started_over = None;
        }
    }
}

impl Follower for Folders {
    fn look(&mut self, first: bool) -> Result<(), WatchError> {
        self.pending.clear();
        self.due = None;
        let root = self.shared.root.clone();
        self.scan(&root, first)?;
        self.look_for_missed();
        Ok(())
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
                if self.is_late(&path) {
                    continue;
                }
                self.shared.add(&path, ChangeKind::Updated);
                continue;
            }
            let is_folder = self.shared.look_at(&path)?;
            match (is_folder, path.parent(), path.file_name()) {
                (Some(false), ..) => drop(self.remember(&path)),
                // If it comes back, it is new again.
                (None, Some(folder), Some(name)) => {
                    if let Some(told) = self.made.get_mut(folder) {
                        told.remove(name);
                    }
                }
                _ => {}
            }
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
        self.look_for_missed();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use super::super::Precision;
    use super::super::together::Together;
    use super::*;
    use crate::adapters::files::TestFolder;

    /// How many folders are watched after the first look, and whether that was a success.
    fn first_look(base: &TestFolder, ignored: &[&str], limit: usize) -> (usize, bool) {
        let shared = Arc::new(Shared::new(&base.0, Precision::Changes));
        shared.ignore(ignored.iter().map(|name| base.0.join(name)));
        let member = Together::new().unwrap().join(mpsc::channel().0);
        let mut folders = Folders::new(shared, member, limit);
        let is_done = folders.look(true).is_ok();
        (folders.watched.len(), is_done)
    }

    #[test]
    fn a_folder_that_is_made_again_all_the_time_is_no_error() {
        let base = TestFolder::new();
        let shared = Arc::new(Shared::new(&base.0, Precision::Changes));
        let member = Together::new().unwrap().join(mpsc::channel().0);
        let mut folders = Folders::new(shared, member, LIMIT);
        let folder = base.0.join("folder");
        let is_over = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !is_over.load(Ordering::Relaxed) {
                    fs::create_dir(&folder).unwrap();
                    fs::remove_dir(&folder).unwrap();
                }
            });
            let error = (0..500).find_map(|_| folders.attend(&folder).err());
            is_over.store(true, Ordering::Relaxed);
            assert_eq!(error, None);
        });
    }

    #[test]
    fn too_many_folders_are_not_watched_first() {
        let base = TestFolder::new();
        for name in ["a", "b", "c", "d"] {
            fs::create_dir(base.0.join(name)).unwrap();
        }
        assert_eq!(first_look(&base, &[], 5), (5, true));
        // Only the folder that they are in.
        assert_eq!(first_look(&base, &[], 4), (1, false));
        assert_eq!(first_look(&base, &["a", "b"], 3), (3, true));
    }
}
