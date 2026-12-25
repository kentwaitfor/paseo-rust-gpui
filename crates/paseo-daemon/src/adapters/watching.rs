//! Tells when something changes in a folder, however deep. It uses what the system offers for this.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use indexmap::IndexMap;
use notify::event::{EventKind, EventKindMask, ModifyKind};
use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::Notify;

/// Changes that come this close together are told together.
const TOGETHER: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Created,
    Updated,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    pub kind: ChangeKind,
}

/// How much somebody needs to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precision {
    /// What was made, changed and deleted. This has a limit, see [`WatchError::TooLarge`].
    Exact,
    /// Only that something changed, always as [`ChangeKind::Updated`]. If the system lost count, the
    /// change is one of the watched folder itself. Enough for whoever reads everything again.
    Changes,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WatchError {
    #[error("File observation requires a directory: {}", .0.display())]
    NotAFolder(PathBuf),
    /// [`Precision::Changes`] may still work.
    #[error("Recursive file observation exceeded {limit} entries under {}", root.display())]
    #[expect(
        dead_code,
        reason = "the limits come with the list of everything in the folder"
    )]
    TooLarge { root: PathBuf, limit: usize },
    #[error("{0}")]
    Failed(String),
}

/// A folder that is watched until this is dropped.
pub struct Watch {
    shared: Arc<Shared>,
    /// `None` only while this is dropped.
    watcher: Option<RecommendedWatcher>,
}

struct Shared {
    root: PathBuf,
    precision: Precision,
    state: Mutex<State>,
    news: Notify,
}

#[derive(Default)]
struct State {
    ignored: HashSet<PathBuf>,
    /// The last change of each path that nobody has heard of yet.
    changes: IndexMap<PathBuf, ChangeKind>,
    failed: Option<WatchError>,
    ended: bool,
}

/// Starts to watch a folder with everything in it. Nothing is told about the `ignored` paths and what
/// is in them. Dropping the future gives up.
pub async fn watch(
    root: &Path,
    ignored: impl IntoIterator<Item = PathBuf>,
    precision: Precision,
) -> Result<Watch, WatchError> {
    let about = tokio::fs::metadata(root).await;
    if !about.map_err(|error| failed(&error))?.is_dir() {
        return Err(WatchError::NotAFolder(root.into()));
    }
    let shared = Arc::new(Shared {
        root: root.into(),
        precision,
        state: Mutex::default(),
        news: Notify::new(),
    });
    let mut watch = Watch {
        shared: Arc::clone(&shared),
        watcher: None,
    };
    shared.ignore(ignored);
    // The system can take a while.
    let start = tokio::task::spawn_blocking(move || {
        let told = Arc::clone(&shared);
        // Linked folders can be anywhere, so they are not watched.
        let config = Config::default()
            .with_follow_symlinks(false)
            .with_event_kinds(EventKindMask::CORE);
        let mut watcher = RecommendedWatcher::new(move |event| told.take(event), config)?;
        watcher.watch(&shared.root, RecursiveMode::Recursive)?;
        Ok::<_, notify::Error>(watcher)
    });
    let watcher = start.await.map_err(|error| failed(&error))?;
    watch.watcher = Some(watcher.map_err(|error| failed(&error))?);
    Ok(watch)
}

fn failed(error: &impl ToString) -> WatchError {
    WatchError::Failed(error.to_string())
}

impl Watch {
    /// The next changes, each path once. After an error, the folder is not watched any more, and then
    /// comes `None`. Dropping the future loses nothing.
    pub async fn next(&self) -> Option<Result<Vec<Change>, WatchError>> {
        loop {
            // Asked for first, so that nothing is missed in between.
            let news = self.shared.news.notified();
            let has_changes = {
                let mut state = self.shared.state();
                if let Some(error) = state.failed.take() {
                    state.ended = true;
                    state.changes.clear();
                    return Some(Err(error));
                }
                if state.ended {
                    return None;
                }
                !state.changes.is_empty()
            };
            if !has_changes {
                news.await;
                continue;
            }
            tokio::time::sleep(TOGETHER).await;
            let mut state = self.shared.state();
            if state.failed.is_none() && !state.changes.is_empty() {
                let changes = std::mem::take(&mut state.changes).into_iter();
                let changes = changes.map(|(path, kind)| Change { path, kind });
                return Some(Ok(changes.collect()));
            }
        }
    }

    /// Ignores these paths from now on, and no others. Afterwards, nothing more is told about them,
    /// and paths that are not ignored any more are watched.
    pub async fn ignore(&self, paths: impl IntoIterator<Item = PathBuf>) -> Result<(), WatchError> {
        self.shared.ignore(paths);
        Ok(())
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(watcher) = self.watcher.take() {
            // This waits for the system.
            std::thread::spawn(move || drop(watcher));
        }
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ignore(&self, paths: impl IntoIterator<Item = PathBuf>) {
        let mut state = self.state();
        let paths = paths.into_iter();
        // The folder itself cannot be ignored.
        state.ignored = paths.filter(|path| *path != self.root).collect();
        let State {
            ignored, changes, ..
        } = &mut *state;
        changes.retain(|path, _| !is_ignored(ignored, path));
    }

    fn take(&self, event: notify::Result<notify::Event>) {
        let event = match event {
            Ok(event) => event,
            Err(error) => return self.fail(&error),
        };
        if event.need_rescan() || event.paths.is_empty() {
            return self.add(&self.root, ChangeKind::Updated);
        }
        let only_updated = match event.kind {
            EventKind::Access(_) => return,
            EventKind::Modify(ModifyKind::Name(_)) => false,
            EventKind::Modify(_) => true,
            _ => false,
        };
        for path in &event.paths {
            if self.precision == Precision::Changes || only_updated {
                self.add(path, ChangeKind::Updated);
                continue;
            }
            // Events can be late and can stand for more than one change, so only the disk knows.
            match std::fs::metadata(path) {
                Ok(_) => self.add(path, ChangeKind::Created),
                Err(error) if is_missing(&error) => self.add(path, ChangeKind::Deleted),
                Err(error) => self.fail(&error),
            }
        }
    }

    fn add(&self, path: &Path, kind: ChangeKind) {
        let mut state = self.state();
        if state.ended || is_ignored(&state.ignored, path) {
            return;
        }
        let before = state.changes.get(path).copied();
        state.changes.insert(path.into(), merged(before, kind));
        drop(state);
        self.news.notify_one();
    }

    fn fail(&self, error: &impl ToString) {
        let mut state = self.state();
        if !state.ended && state.failed.is_none() {
            state.failed = Some(failed(error));
        }
        drop(state);
        self.news.notify_one();
    }
}

fn is_ignored(ignored: &HashSet<PathBuf>, path: &Path) -> bool {
    !ignored.is_empty() && path.ancestors().any(|above| ignored.contains(above))
}

fn is_missing(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    matches!(error.kind(), NotFound | NotADirectory)
}

/// What two changes of one path are together.
fn merged(before: Option<ChangeKind>, next: ChangeKind) -> ChangeKind {
    use ChangeKind::{Created, Deleted, Updated};
    match (before, next) {
        (Some(Created), Deleted) | (Some(Deleted), Created) => Updated,
        (Some(Created), _) => Created,
        (_, next) => next,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::adapters::files::TestFolder;

    const LONG: Duration = Duration::from_secs(20);

    async fn watched(root: &Path, ignored: &[&str], precision: Precision) -> Watch {
        // Otherwise the system may still tell how the folder was made.
        tokio::time::sleep(Duration::from_millis(300)).await;
        let ignored: Vec<_> = ignored.iter().map(|name| root.join(name)).collect();
        watch(root, ignored, precision).await.unwrap()
    }

    /// Everything that is told until this path is among it.
    async fn until(watch: &Watch, path: &Path) -> Vec<Change> {
        let mut all = vec![];
        let wait = async {
            while !all.iter().any(|change: &Change| change.path == path) {
                all.extend(watch.next().await.unwrap().unwrap());
            }
        };
        let came = tokio::time::timeout(LONG, wait).await;
        assert!(came.is_ok(), "{path:?} is not in {all:?}");
        all
    }

    fn kind(changes: &[Change], path: &Path) -> Option<ChangeKind> {
        let of_path = changes.iter().rfind(|change| change.path == path);
        of_path.map(|change| change.kind)
    }

    #[tokio::test]
    async fn tells_what_was_made_and_deleted() {
        let folder = TestFolder::new();
        let root = &*folder.0;
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/b/old"), "1").unwrap();
        let watch = watched(root, &[], Precision::Exact).await;

        fs::write(root.join("a/b/new"), "1").unwrap();
        let told = until(&watch, &root.join("a/b/new")).await;
        assert_eq!(
            kind(&told, &root.join("a/b/new")),
            Some(ChangeKind::Created)
        );

        fs::remove_file(root.join("a/b/old")).unwrap();
        let told = until(&watch, &root.join("a/b/old")).await;
        assert_eq!(
            kind(&told, &root.join("a/b/old")),
            Some(ChangeKind::Deleted)
        );
    }

    #[tokio::test]
    async fn tells_only_that_something_changed() {
        let folder = TestFolder::new();
        let root = &*folder.0;
        let watch = watched(root, &[], Precision::Changes).await;
        fs::write(root.join("new"), "1").unwrap();
        let told = until(&watch, &root.join("new")).await;
        assert!(told.iter().all(|change| change.kind == ChangeKind::Updated));
    }

    #[tokio::test]
    async fn says_nothing_about_ignored_folders() {
        let folder = TestFolder::new();
        let root = &*folder.0;
        for name in ["out", "out-of-it"] {
            fs::create_dir(root.join(name)).unwrap();
        }
        let watch = watched(root, &["out"], Precision::Changes).await;
        fs::write(root.join("out/1"), "1").unwrap();
        fs::write(root.join("out-of-it/1"), "1").unwrap();
        let told = until(&watch, &root.join("out-of-it/1")).await;
        assert_eq!(kind(&told, &root.join("out/1")), None);

        watch.ignore([root.join("out-of-it")]).await.unwrap();
        fs::write(root.join("out-of-it/2"), "1").unwrap();
        fs::write(root.join("out/2"), "1").unwrap();
        let told = until(&watch, &root.join("out/2")).await;
        assert_eq!(kind(&told, &root.join("out-of-it/2")), None);
    }

    #[tokio::test]
    async fn watches_only_folders() {
        let folder = TestFolder::new();
        let file = folder.0.join("file");
        let missing = watch(&file, [], Precision::Exact).await.err().unwrap();
        assert!(matches!(missing, WatchError::Failed(_)));
        fs::write(&file, "1").unwrap();
        let error = watch(&file, [], Precision::Exact).await.err().unwrap();
        assert_eq!(error, WatchError::NotAFolder(file));
    }

    #[tokio::test]
    async fn tells_of_an_error_once_and_then_nothing() {
        let folder = TestFolder::new();
        let watch = watched(&folder.0, &[], Precision::Exact).await;
        watch.shared.add(&folder.0.join("a"), ChangeKind::Created);
        watch.shared.take(Err(notify::Error::generic("lost")));
        let Some(Err(WatchError::Failed(error))) = watch.next().await else {
            panic!("no error");
        };
        assert!(error.contains("lost"), "{error}");
        watch.shared.add(&folder.0.join("b"), ChangeKind::Created);
        assert_eq!(watch.next().await, None);
    }

    #[test]
    fn changes_of_one_path_become_one() {
        use ChangeKind::{Created, Deleted, Updated};
        let cases = [
            (None, Deleted, Deleted),
            (Some(Created), Updated, Created),
            (Some(Created), Deleted, Updated),
            (Some(Deleted), Created, Updated),
            (Some(Updated), Deleted, Deleted),
            (Some(Updated), Created, Created),
        ];
        for (before, next, both) in cases {
            assert_eq!(merged(before, next), both, "{before:?} and {next:?}");
        }
    }
}
