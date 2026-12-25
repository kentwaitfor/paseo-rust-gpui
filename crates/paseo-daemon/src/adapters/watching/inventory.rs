//! Keeps a list of everything in a watched folder. macOS leaves out changes when many come at once,
//! and the list shows what they were.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use notify::RecommendedWatcher;

use super::follower::Follower;
use super::{ChangeKind, Shared, WatchError, failed, is_missing, only_updates};

/// Every entry costs memory and time.
pub const LIMIT: usize = 250_000;

/// How long it has to be quiet before a check, and how long a check can be put off.
#[derive(Debug, Clone, Copy)]
struct Patience {
    quiet: Duration,
    most: Duration,
}

/// Something is known to have changed in a way that the event did not tell.
const NEEDED: Patience = Patience {
    quiet: Duration::from_millis(500),
    most: Duration::from_secs(5),
};
/// The events told everything, unless the system left one out.
const OPTIONAL: Patience = Patience {
    quiet: Duration::from_secs(8),
    most: Duration::from_secs(8),
};
/// For the look at everything.
const ALL: Patience = Patience {
    quiet: Duration::from_secs(30),
    most: Duration::from_secs(5 * 60),
};
const BETWEEN_ALL: Duration = Duration::from_secs(30);

/// What is directly in a folder.
#[derive(Debug, Default)]
struct Listing {
    folders: HashSet<PathBuf>,
    files: HashSet<PathBuf>,
}

type Tree = HashMap<PathBuf, Listing>;

/// Changes that were not checked yet.
#[derive(Debug, Clone, Copy)]
struct Unchecked {
    since: Instant,
    last: Instant,
}

impl Unchecked {
    fn more(before: Option<Self>, now: Instant) -> Self {
        let since = before.map_or(now, |before| before.since);
        Self { since, last: now }
    }

    fn due(self, patience: Patience) -> Instant {
        (self.last + patience.quiet).min(self.since + patience.most)
    }
}

pub struct Inventory {
    shared: Arc<Shared>,
    /// Only kept, because the system stops when it is dropped.
    _watcher: RecommendedWatcher,
    limit: usize,
    tree: Tree,
    /// How many files and folders are in the tree.
    count: usize,
    /// Folders to be read again.
    needed: HashSet<PathBuf>,
    /// Folders to be read again with everything in them.
    needed_whole: HashSet<PathBuf>,
    /// Folders to be read again some time.
    optional: HashSet<PathBuf>,
    unchecked: Option<Unchecked>,
    all_unchecked: Option<Unchecked>,
    looked_at_all: Instant,
}

impl Inventory {
    pub fn new(shared: Arc<Shared>, watcher: RecommendedWatcher, limit: usize) -> Self {
        Self {
            shared,
            _watcher: watcher,
            limit,
            tree: Tree::new(),
            count: 0,
            needed: HashSet::new(),
            needed_whole: HashSet::new(),
            optional: HashSet::new(),
            unchecked: None,
            all_unchecked: None,
            looked_at_all: Instant::now(),
        }
    }

    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.count
    }

    fn within_limit(&self, count: usize) -> Result<(), WatchError> {
        if count <= self.limit {
            return Ok(());
        }
        Err(WatchError::TooLarge {
            root: self.shared.root.clone(),
            limit: self.limit,
        })
    }

    /// What is in a folder, or `None` if it is gone or ignored. The watched folder has to be there.
    fn read(&self, folder: &Path) -> Result<Option<Listing>, WatchError> {
        if self.shared.ignores(folder) {
            return Ok(None);
        }
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if is_missing(&error) && folder != self.shared.root => return Ok(None),
            Err(error) => return Err(failed(&error)),
        };
        let mut listing = Listing::default();
        for entry in entries.flatten() {
            let path = entry.path();
            if self.shared.ignores(&path) {
                continue;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                listing.folders.insert(path);
            } else {
                listing.files.insert(path);
            }
        }
        Ok(Some(listing))
    }

    /// Everything from this folder on. Empty if it is gone.
    fn read_whole(&self, from: &Path) -> Result<Tree, WatchError> {
        let mut tree = Tree::new();
        let mut count = 0;
        let mut left = vec![from.to_path_buf()];
        while let Some(folder) = left.pop() {
            if self.shared.is_over() {
                break;
            }
            if let Some(listing) = self.read(&folder)? {
                count += 1 + listing.files.len();
                self.within_limit(count)?;
                left.extend(listing.folders.iter().cloned());
                tree.insert(folder, listing);
            }
        }
        Ok(tree)
    }

    fn put(&mut self, folder: PathBuf, listing: Listing) {
        self.count += 1 + listing.files.len();
        if let Some(before) = self.tree.insert(folder, listing) {
            self.count -= 1 + before.files.len();
        }
    }

    /// Takes everything out of the tree that is in this folder, and the folder.
    fn take_out(&mut self, from: &Path) -> Tree {
        let mut out = Tree::new();
        let mut left = vec![from.to_path_buf()];
        while let Some(folder) = left.pop() {
            if let Some(listing) = self.tree.remove(&folder) {
                self.count -= 1 + listing.files.len();
                left.extend(listing.folders.iter().cloned());
                out.insert(folder, listing);
            }
        }
        out
    }

    /// Reads a folder with everything in it again, and tells what is not as before.
    fn check_whole(&mut self, from: &Path) -> Result<(), WatchError> {
        let next = self.read_whole(from)?;
        if self.shared.is_over() {
            return Ok(());
        }
        let before = self.take_out(from);
        self.tell_differences(&before, &next);
        let listing = from.parent().and_then(|above| self.tree.get_mut(above));
        if let Some(listing) = listing.filter(|_| *from != *self.shared.root) {
            if next.contains_key(from) {
                listing.folders.insert(from.into());
            } else {
                listing.folders.remove(from);
            }
        }
        for (folder, listing) in next {
            self.put(folder, listing);
        }
        self.within_limit(self.count)
    }

    fn tell_differences(&self, before: &Tree, next: &Tree) {
        let has = |tree: &Tree, folder: &Path, file: &Path| {
            let listing = tree.get(folder);
            listing.is_some_and(|listing| listing.files.contains(file))
        };
        for (folder, listing) in next {
            for file in listing
                .files
                .iter()
                .filter(|file| !has(before, folder, file))
            {
                self.shared.add(file, ChangeKind::Created);
            }
        }
        for (folder, listing) in before {
            for file in listing.files.iter().filter(|file| !has(next, folder, file)) {
                self.shared.add(file, ChangeKind::Deleted);
            }
            if !next.contains_key(folder) {
                self.shared.add(folder, ChangeKind::Deleted);
            }
        }
    }

    /// Reads a folder again, and of what is in it only the new folders.
    fn check_folder(&mut self, folder: &Path) -> Result<(), WatchError> {
        let Some(before) = self.tree.get(folder) else {
            return self.check_whole(folder);
        };
        let Some(next) = self.read(folder)? else {
            return self.check_whole(folder);
        };
        let made = next.files.difference(&before.files);
        let deleted = before.files.difference(&next.files);
        for file in made {
            self.shared.add(file, ChangeKind::Created);
        }
        for file in deleted {
            self.shared.add(file, ChangeKind::Deleted);
        }
        let other = before.folders.symmetric_difference(&next.folders);
        let other: Vec<_> = other.cloned().collect();
        self.put(folder.into(), next);
        for folder in other {
            self.check_whole(&folder)?;
        }
        self.within_limit(self.count)
    }

    fn check_all(&mut self) -> Result<(), WatchError> {
        self.needed.clear();
        self.needed_whole.clear();
        self.optional.clear();
        self.unchecked = None;
        self.all_unchecked = None;
        let root = self.shared.root.clone();
        self.check_whole(&root)?;
        self.looked_at_all = Instant::now();
        Ok(())
    }

    fn next_check(&self) -> Option<Instant> {
        let is_optional = self.needed.is_empty() && self.needed_whole.is_empty();
        let patience = if is_optional { OPTIONAL } else { NEEDED };
        self.unchecked.map(|unchecked| unchecked.due(patience))
    }

    fn next_check_of_all(&self) -> Option<Instant> {
        let unchecked = self.all_unchecked?;
        let quiet = unchecked.last + ALL.quiet;
        let due = quiet.max(self.looked_at_all + BETWEEN_ALL);
        Some(due.min(unchecked.since + ALL.most))
    }

    /// Something changed, so there will be a check.
    fn note(&mut self) {
        let now = Instant::now();
        self.unchecked = Some(Unchecked::more(self.unchecked, now));
        self.all_unchecked = Some(Unchecked::more(self.all_unchecked, now));
    }

    fn changed(&mut self, path: PathBuf, only_updated: bool) -> Result<(), WatchError> {
        let above = path.parent().filter(|_| path != self.shared.root);
        let above = above.unwrap_or(&self.shared.root).to_path_buf();
        let is_known_folder = self.tree.contains_key(&path);
        self.optional.insert(above.clone());
        self.note();
        if only_updated {
            self.shared.add(&path, ChangeKind::Updated);
            if is_known_folder {
                self.needed_whole.insert(path);
                return Ok(());
            }
            let listing = self.tree.get(&above);
            if listing.is_some_and(|listing| listing.files.contains(&path)) {
                return Ok(());
            }
            // The system can tell of a new file as if it was only changed.
        } else if is_known_folder {
            self.needed.insert(above.clone());
        }
        match self.shared.look_at(&path)? {
            Some(true) if is_known_folder => {
                self.needed_whole.insert(path);
            }
            Some(true) => {
                self.needed.insert(above);
            }
            Some(false) => match self.tree.get_mut(&above) {
                // It is known from now on, so that it is missed if nothing tells of its end.
                Some(listing) => self.count += usize::from(listing.files.insert(path)),
                None => {
                    self.needed.insert(above);
                }
            },
            None => {
                if let Some(listing) = self.tree.get_mut(&above) {
                    self.count -= usize::from(listing.files.remove(&path));
                }
            }
        }
        Ok(())
    }
}

impl Follower for Inventory {
    fn look(&mut self, first: bool) -> Result<(), WatchError> {
        if !first {
            return self.check_all();
        }
        let tree = self.read_whole(&self.shared.root)?;
        for (folder, listing) in tree {
            self.put(folder, listing);
        }
        self.looked_at_all = Instant::now();
        Ok(())
    }

    fn take(&mut self, event: notify::Event) -> Result<(), WatchError> {
        if event.need_rescan() || event.paths.is_empty() {
            self.shared.add(&self.shared.root, ChangeKind::Updated);
            self.needed.insert(self.shared.root.clone());
            self.note();
            return Ok(());
        }
        let only_updated = only_updates(event.kind);
        for path in event.paths {
            if !self.shared.ignores(&path) {
                self.changed(path, only_updated)?;
            }
        }
        Ok(())
    }

    fn due(&self) -> Option<Instant> {
        let both = self
            .next_check()
            .into_iter()
            .chain(self.next_check_of_all());
        both.min()
    }

    fn check(&mut self) -> Result<(), WatchError> {
        let now = Instant::now();
        if self.next_check_of_all().is_some_and(|due| due <= now) {
            return self.check_all();
        }
        if self.next_check().is_none_or(|due| due > now) {
            return Ok(());
        }
        self.unchecked = None;
        let needed = std::mem::take(&mut self.needed);
        let whole = std::mem::take(&mut self.needed_whole);
        let optional = std::mem::take(&mut self.optional);
        for folder in &needed {
            self.check_folder(folder)?;
        }
        for folder in &whole {
            let above = |folder: &Path| folder.ancestors().skip(1).any(|one| whole.contains(one));
            if !above(folder) && self.tree.contains_key(folder) {
                self.check_whole(folder)?;
            }
        }
        for folder in &optional {
            let is_done = needed.contains(folder);
            if !is_done && !folder.ancestors().any(|one| whole.contains(one)) {
                self.check_folder(folder)?;
            }
        }
        Ok(())
    }
}
