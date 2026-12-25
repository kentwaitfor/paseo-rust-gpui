//! Tells when folders may have got or lost a repository.

use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use notify::{Config, PathOp, RecommendedWatcher, Watcher};
use tokio::sync::Notify;

/// Watches the top of folders, and nothing below. One for all of them, because the system allows
/// only so many.
pub struct Arrivals {
    /// `None` if the system does not allow it.
    watcher: Option<RecommendedWatcher>,
    folders: HashSet<PathBuf>,
}

impl Arrivals {
    /// `told` hears of every change of a `.git` in one of the folders, and sometimes for nothing.
    pub fn new(told: Arc<Notify>) -> Self {
        let watcher = RecommendedWatcher::new(
            move |event: notify::Result<notify::Event>| {
                let is_news = event.map_or(true, |event| {
                    let mut paths = event.paths.iter();
                    let is_about =
                        |path: &PathBuf| path.file_name().is_some_and(|name| name == ".git");
                    event.need_rescan() || event.paths.is_empty() || paths.any(is_about)
                });
                if is_news {
                    told.notify_one();
                }
            },
            Config::default(),
        );
        if let Err(error) = &watcher {
            tracing::warn!(%error, "new repositories are only found now and then");
        }
        Self {
            watcher: watcher.ok(),
            folders: HashSet::new(),
        }
    }

    /// Watches these folders and no others. One that cannot be watched is tried again the next
    /// time. This waits for the system.
    pub fn watch(&mut self, folders: &HashSet<PathBuf>) {
        let Some(watcher) = &mut self.watcher else {
            return;
        };
        for folder in self.folders.extract_if(|folder| !folders.contains(folder)) {
            // The system stops by itself if the folder is gone.
            let _ = watcher.unwatch(&folder);
        }
        let new: Vec<PathBuf> = folders.difference(&self.folders).cloned().collect();
        self.folders.extend(new.iter().cloned());
        let mut left = new.into_iter().map(PathOp::watch_non_recursive).collect();
        while let Err(error) = watcher.update_paths(left) {
            if let Some(PathOp::Watch(folder, _)) = &error.origin {
                tracing::debug!(folder = %folder.display(), %error, "cannot watch a folder");
                self.folders.remove(folder);
            }
            left = error.remaining;
        }
    }
}

/// What tells one repository in a folder from another one, or from none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark(Option<(u64, u64, Option<i64>)>);

impl Mark {
    pub fn of(folder: &Path) -> io::Result<Self> {
        let mark = |about: &Metadata| {
            // In an extra worktree, it is a file that names the repository.
            let written = about.is_file().then(|| about.mtime());
            (about.dev(), about.ino(), written)
        };
        match fs::metadata(folder.join(".git")) {
            Ok(about) => Ok(Self(Some(mark(&about)))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self(None)),
            Err(error) => Err(error),
        }
    }

    pub fn is_there(&self) -> bool {
        self.0.is_some()
    }
}
