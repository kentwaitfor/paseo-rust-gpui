//! Tells when something changes in a folder, however deep. It uses what the system offers for this.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use indexmap::IndexMap;
use notify::event::{EventKind, EventKindMask, ModifyKind};
use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::{Notify, oneshot};

use folders::Folders;
use follower::{Follower, Message};
use inventory::Inventory;
use together::Together;

mod folders;
mod follower;
mod inventory;
mod together;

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
    TooLarge { root: PathBuf, limit: usize },
    #[error("{0}")]
    Failed(String),
}

/// A folder that is watched until this is dropped.
pub struct Watch {
    shared: Arc<Shared>,
    /// `None` only while the watch starts.
    source: Option<Source>,
}

/// Where the changes come from.
enum Source {
    /// Straight from the system, which can watch a folder with everything in it.
    System(RecommendedWatcher),
    /// From what keeps track of the folder.
    Follower(mpsc::Sender<Message>),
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
    let shared = Arc::new(Shared::new(root, precision));
    // It ends also if nobody waits for its start any more.
    let mut watch = Watch {
        shared: Arc::clone(&shared),
        source: None,
    };
    watch.shared.ignore(ignored);
    let whole = cfg!(target_os = "macos");
    watch.source = Some(match precision {
        Precision::Changes if whole => Source::System(straight(shared).await?),
        Precision::Exact if whole => {
            let make = |shared: Arc<Shared>, news: mpsc::Sender<Message>| {
                let mut watcher = alone(news)?;
                watcher.watch(&shared.root, RecursiveMode::Recursive)?;
                Ok(Inventory::new(shared, watcher, inventory::LIMIT))
            };
            Source::Follower(follow(shared, make).await?)
        }
        _ => {
            let make = |shared, news| {
                let member = Together::of_the_daemon()?.join(news);
                Ok(Folders::new(shared, member, folders::LIMIT))
            };
            Source::Follower(follow(shared, make).await?)
        }
    });
    Ok(watch)
}

fn watcher(told: impl notify::EventHandler) -> notify::Result<RecommendedWatcher> {
    // Linked folders can be anywhere, so they are not watched.
    let config = Config::default()
        .with_follow_symlinks(false)
        .with_event_kinds(EventKindMask::CORE);
    RecommendedWatcher::new(told, config)
}

/// A watcher for a single follower.
fn alone(news: mpsc::Sender<Message>) -> notify::Result<RecommendedWatcher> {
    watcher(move |event| {
        let _ = news.send(Message::Event(event));
    })
}

/// Passes on what the system tells.
async fn straight(shared: Arc<Shared>) -> Result<RecommendedWatcher, WatchError> {
    // The system can take a while.
    let start = tokio::task::spawn_blocking(move || {
        let told = Arc::clone(&shared);
        let mut watcher = watcher(move |event| told.take(event))?;
        watcher.watch(&shared.root, RecursiveMode::Recursive)?;
        Ok::<_, notify::Error>(watcher)
    });
    let watcher = start.await.map_err(|error| failed(&error))?;
    watcher.map_err(|error| failed(&error))
}

/// Starts to keep track of a folder, and waits for the first look at everything in it.
async fn follow<F: Follower>(
    shared: Arc<Shared>,
    make: impl FnOnce(Arc<Shared>, mpsc::Sender<Message>) -> notify::Result<F> + Send + 'static,
) -> Result<mpsc::Sender<Message>, WatchError> {
    let (sender, messages) = mpsc::channel();
    let (ready, is_ready) = oneshot::channel();
    let events = sender.clone();
    let run = move || match make(Arc::clone(&shared), events) {
        Ok(follower) => follower::run(follower, &messages, &shared, ready),
        Err(error) => {
            let _ = ready.send(Err(failed(&error)));
        }
    };
    let thread = std::thread::Builder::new().name("watch".into());
    thread.spawn(run).map_err(|error| failed(&error))?;
    is_ready.await.map_err(|error| failed(&error))??;
    Ok(sender)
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
        let Some(Source::Follower(follower)) = &self.source else {
            return Ok(());
        };
        let (done, is_done) = oneshot::channel();
        // After an error, nobody answers, and there is nothing to ignore either.
        let _ = follower.send(Message::Ignored(done));
        is_done.await.unwrap_or(Ok(()))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.shared.state().ended = true;
        match self.source.take() {
            // This waits for the system.
            Some(Source::System(watcher)) => {
                std::thread::spawn(move || drop(watcher));
            }
            Some(Source::Follower(follower)) => {
                let _ = follower.send(Message::End);
            }
            None => {}
        }
    }
}

impl Shared {
    fn new(root: &Path, precision: Precision) -> Self {
        Self {
            root: root.into(),
            precision,
            state: Mutex::default(),
            news: Notify::new(),
        }
    }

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

    /// Nobody listens any more.
    fn is_over(&self) -> bool {
        self.state().ended
    }

    fn ignores(&self, path: &Path) -> bool {
        is_ignored(&self.state().ignored, path)
    }

    /// Takes an event without a closer look.
    fn take(&self, event: notify::Result<notify::Event>) {
        match event {
            Err(error) => self.fail(failed(&error)),
            Ok(event) if event.need_rescan() || event.paths.is_empty() => {
                self.add(&self.root, ChangeKind::Updated);
            }
            Ok(event) => {
                for path in &event.paths {
                    self.add(path, ChangeKind::Updated);
                }
            }
        }
    }

    /// Tells whether a path is there now. Events can be late and can stand for more than one change,
    /// so only the disk knows. Says whether it is a folder, or `None` if it is gone.
    fn look_at(&self, path: &Path) -> Result<Option<bool>, WatchError> {
        match std::fs::metadata(path) {
            Ok(about) => {
                self.add(path, ChangeKind::Created);
                Ok(Some(about.is_dir()))
            }
            Err(error) if is_missing(&error) => {
                self.add(path, ChangeKind::Deleted);
                Ok(None)
            }
            Err(error) => Err(failed(&error)),
        }
    }

    fn add(&self, path: &Path, kind: ChangeKind) {
        let mut state = self.state();
        if state.ended || is_ignored(&state.ignored, path) {
            return;
        }
        let kind = match self.precision {
            Precision::Exact => kind,
            Precision::Changes => ChangeKind::Updated,
        };
        let before = state.changes.get(path).copied();
        state.changes.insert(path.into(), merged(before, kind));
        drop(state);
        self.news.notify_one();
    }

    fn fail(&self, error: WatchError) {
        let mut state = self.state();
        if !state.ended && state.failed.is_none() {
            state.failed = Some(error);
        }
        drop(state);
        self.news.notify_one();
    }
}

fn is_ignored(ignored: &HashSet<PathBuf>, path: &Path) -> bool {
    !ignored.is_empty() && path.ancestors().any(|above| ignored.contains(above))
}

/// Whether an event is only about what is in a file, or about its rights and times.
fn only_updates(kind: EventKind) -> bool {
    matches!(kind, EventKind::Modify(kind) if !matches!(kind, ModifyKind::Name(_)))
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
mod tests;
