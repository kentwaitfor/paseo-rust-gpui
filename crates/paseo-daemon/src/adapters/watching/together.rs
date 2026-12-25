//! One watcher of the system for all folders that the daemon watches. Linux gives all programs of a user
//! only 128 of them together, and that is not enough for a repository with many worktrees.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, mpsc};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use super::follower::Message;

/// What stays the same if a folder is renamed.
pub type Identity = (u64, u64);

/// Watches single folders for as many followers as there are.
pub struct Together {
    system: Mutex<System>,
    listeners: Arc<Mutex<Listeners>>,
}

struct System {
    watcher: RecommendedWatcher,
    watched: HashMap<PathBuf, Identity>,
    last_member: u64,
}

/// Is never locked while the system is asked for something, because the system waits for this lock.
#[derive(Default)]
struct Listeners {
    members: HashMap<u64, mpsc::Sender<Message>>,
    /// Who watches each folder.
    folders: HashMap<PathBuf, HashSet<u64>>,
}

/// The part of one follower. What it watches ends when this is dropped.
pub struct Member {
    together: Arc<Together>,
    number: u64,
    folders: HashSet<PathBuf>,
}

impl Together {
    pub fn new() -> notify::Result<Arc<Self>> {
        let listeners = Arc::new(Mutex::new(Listeners::default()));
        let tell = Arc::clone(&listeners);
        let watcher = super::watcher(move |event| locked(&tell).tell(event))?;
        let system = System {
            watcher,
            watched: HashMap::new(),
            last_member: 0,
        };
        Ok(Arc::new(Self {
            system: Mutex::new(system),
            listeners,
        }))
    }

    /// The one of this daemon. It ends when nobody uses it.
    pub fn of_the_daemon() -> notify::Result<Arc<Self>> {
        static ONE: Mutex<Weak<Together>> = Mutex::new(Weak::new());
        let mut one = locked(&ONE);
        if let Some(together) = one.upgrade() {
            return Ok(together);
        }
        let together = Self::new()?;
        *one = Arc::downgrade(&together);
        Ok(together)
    }

    pub fn join(self: Arc<Self>, news: mpsc::Sender<Message>) -> Member {
        let number = {
            let mut system = locked(&self.system);
            system.last_member += 1;
            system.last_member
        };
        locked(&self.listeners).members.insert(number, news);
        Member {
            together: self,
            number,
            folders: HashSet::new(),
        }
    }
}

impl Member {
    /// Watches this folder, but not what is in the folders in it.
    pub fn watch(&mut self, folder: &Path, identity: Identity) -> notify::Result<()> {
        let mut system = locked(&self.together.system);
        // The system follows a folder and not its path, so another folder there needs a new start.
        if system.watched.get(folder).is_some_and(|it| *it != identity) {
            let _ = system.watcher.unwatch(folder);
        }
        // Listens before, so that nothing is missed in between.
        let mut listeners = locked(&self.together.listeners);
        let all = listeners.folders.entry(folder.into()).or_default();
        all.insert(self.number);
        drop(listeners);
        self.folders.insert(folder.into());
        // This also counts if somebody else watches the folder, because the system stops by itself when
        // a folder is gone, and a new one can have the same identity.
        let done = system.watcher.watch(folder, RecursiveMode::NonRecursive);
        match done {
            Ok(()) => drop(system.watched.insert(folder.into(), identity)),
            Err(_) => self.together.leave(self.number, &mut system, folder),
        }
        done
    }

    pub fn unwatch(&mut self, folder: &Path) {
        if self.folders.remove(folder) {
            let mut system = locked(&self.together.system);
            self.together.leave(self.number, &mut system, folder);
        }
    }
}

impl Together {
    fn leave(&self, member: u64, system: &mut System, folder: &Path) {
        let is_last = {
            let mut listeners = locked(&self.listeners);
            let all = listeners.folders.get_mut(folder);
            let is_last = all.is_some_and(|all| all.remove(&member) && all.is_empty());
            if is_last {
                listeners.folders.remove(folder);
            }
            is_last
        };
        if is_last {
            system.watched.remove(folder);
            // The system stops by itself if the folder is gone.
            let _ = system.watcher.unwatch(folder);
        }
    }
}

impl Drop for Member {
    fn drop(&mut self) {
        locked(&self.together.listeners)
            .members
            .remove(&self.number);
        let mut system = locked(&self.together.system);
        for folder in self.folders.drain() {
            self.together.leave(self.number, &mut system, &folder);
        }
    }
}

impl Listeners {
    /// The system names a folder that is watched, or something in it.
    fn tell(&self, event: notify::Result<notify::Event>) {
        let paths = match &event {
            Ok(event) if event.need_rescan() => &[],
            Ok(event) => &event.paths[..],
            Err(error) => &error.paths[..],
        };
        let near = paths.iter().flat_map(|path| [Some(&**path), path.parent()]);
        let members = near.flatten().filter_map(|folder| self.folders.get(folder));
        let mut members: HashSet<u64> = members.flatten().copied().collect();
        if paths.is_empty() {
            // It is about everything.
            members.extend(self.members.keys());
        }
        for news in members.iter().filter_map(|one| self.members.get(one)) {
            let event = match &event {
                Ok(event) => Ok(event.clone()),
                Err(error) => Err(notify::Error::generic(&error.to_string())),
            };
            // Without a follower, nobody wants to know.
            let _ = news.send(Message::Event(event));
        }
    }
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is a single step, so it is whole after a panic.
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

// macOS starts over after each change here, and can then miss what the test does. It does not use this.
#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::time::Duration;

    use super::*;
    use crate::adapters::files::TestFolder;

    fn identity(folder: &Path) -> Identity {
        let about = fs::metadata(folder).unwrap();
        (about.dev(), about.ino())
    }

    fn hears(news: &mpsc::Receiver<Message>, path: &Path) {
        loop {
            match news.recv_timeout(Duration::from_secs(20)).unwrap() {
                Message::Event(Ok(event)) if event.paths.iter().any(|one| one == path) => return,
                _ => {}
            }
        }
    }

    #[test]
    fn a_folder_is_watched_until_nobody_needs_it() {
        let base = TestFolder::new();
        let folder = fs::canonicalize(&base.0).unwrap().join("both");
        fs::create_dir(&folder).unwrap();
        let together = Together::new().unwrap();
        let (tell_first, first_news) = mpsc::channel();
        let (tell_second, second_news) = mpsc::channel();
        let mut first = Arc::clone(&together).join(tell_first);
        let mut second = Arc::clone(&together).join(tell_second);
        first.watch(&folder, identity(&folder)).unwrap();
        second.watch(&folder, identity(&folder)).unwrap();
        fs::write(folder.join("a"), "").unwrap();
        hears(&first_news, &folder.join("a"));
        hears(&second_news, &folder.join("a"));

        first.unwatch(&folder);
        while first_news.try_recv().is_ok() {}
        fs::write(folder.join("b"), "").unwrap();
        hears(&second_news, &folder.join("b"));
        assert!(first_news.try_recv().is_err());

        // Another folder is there now, and one of both noticed it.
        first.watch(&folder, identity(&folder)).unwrap();
        fs::rename(&folder, folder.with_file_name("old")).unwrap();
        fs::create_dir(&folder).unwrap();
        first.unwatch(&folder);
        first.watch(&folder, identity(&folder)).unwrap();
        fs::write(folder.join("c"), "").unwrap();
        hears(&first_news, &folder.join("c"));
        hears(&second_news, &folder.join("c"));

        drop(first);
        assert_eq!(locked(&together.system).watched.len(), 1);
        drop(second);
        assert!(locked(&together.system).watched.is_empty());
        assert!(locked(&together.listeners).folders.is_empty());
        assert!(locked(&together.listeners).members.is_empty());
    }
}
