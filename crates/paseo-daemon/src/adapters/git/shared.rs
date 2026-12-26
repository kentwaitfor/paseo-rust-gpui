//! What Git writes for itself. As in Paseo, each repository is watched once for everybody who wants to know.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use paseo_core::git::{SILENT, Urgency};
use tokio::sync::{Notify, OnceCell};
use tokio::task::JoinHandle;

use super::looks::{Looks, Seen, changes, own_files};
use super::with_urgency;
use crate::adapters::watching::{self, Precision, Watch, WatchError};

/// What one checkout hears. The repository is watched until all of these are dropped.
pub struct Notes {
    _station: Arc<Station>,
    listener: Arc<Listener>,
}

/// Watches the folder that all worktrees of a repository share.
#[derive(Default)]
struct Station {
    listeners: Listeners,
    /// Set once the folder is watched.
    work: OnceCell<Work>,
}

/// Ends when it is dropped.
struct Work(JoinHandle<()>);

type Listeners = Arc<Mutex<Vec<Weak<Listener>>>>;

struct Listener {
    /// The Git folder of the checkout.
    own: PathBuf,
    /// What the files there were like at the last look.
    seen: Mutex<Seen>,
    /// The paths that changed since they were taken the last time.
    changes: Mutex<HashSet<PathBuf>>,
    news: Notify,
}

enum Source {
    Watched(Watch),
    /// There are more folders than the system can watch, as with thousands of branches.
    LookedAt(Looks),
}

impl Notes {
    /// `own` is the Git folder of a checkout, and `common` the one that all worktrees of the repository share. Both
    /// have no links in them. Dropping the future gives up.
    pub async fn of(own: &Path, common: &Path) -> Self {
        Self::at(station(common), own, common, Source::of(common)).await
    }

    /// As with too many folders, and shared with nobody.
    #[cfg(test)]
    pub async fn looked_at(own: &Path, common: &Path) -> Self {
        let error = WatchError::Failed("too many folders".into());
        let source = Source::looked_at(common, &error);
        Self::at(Arc::default(), own, common, source).await
    }

    async fn at(
        station: Arc<Station>,
        own: &Path,
        common: &Path,
        source: impl Future<Output = Source>,
    ) -> Self {
        let listener = Arc::new(Listener::new(own));
        // It listens before the start, so that nothing is missed in between.
        locked(&station.listeners).push(Arc::downgrade(&listener));
        let start = async {
            let (common, source) = (common.to_owned(), source.await);
            let work = work(common, source, Arc::clone(&station.listeners));
            Work(tokio::spawn(work))
        };
        station.work.get_or_init(|| start).await;
        Self {
            _station: station,
            listener,
        }
    }

    /// The paths that changed, also in other worktrees. The shared folder itself stands for anything. Dropping the
    /// future loses nothing.
    pub async fn next(&self) -> HashSet<PathBuf> {
        loop {
            let news = self.listener.news.notified();
            let changes = std::mem::take(&mut *locked(&self.listener.changes));
            if !changes.is_empty() {
                return changes;
            }
            news.await;
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Listener {
    fn new(own: &Path) -> Self {
        Self {
            own: own.into(),
            seen: Mutex::new(own_files(own)),
            changes: Mutex::default(),
            news: Notify::new(),
        }
    }

    fn tell(&self, paths: impl IntoIterator<Item = PathBuf>) {
        locked(&self.changes).extend(paths);
        self.news.notify_one();
    }

    /// Whether files of this checkout changed since the last look. Tells of them.
    fn look(&self) -> bool {
        let now = own_files(&self.own);
        let mut seen = locked(&self.seen);
        let changed = changes(&seen, &now);
        *seen = now;
        let has_news = !changed.is_empty();
        if has_news {
            self.tell(changed);
        }
        has_news
    }
}

/// The one for this folder, or a new one.
fn station(common: &Path) -> Arc<Station> {
    static ALL: Mutex<Option<HashMap<PathBuf, Weak<Station>>>> = Mutex::new(None);
    let mut all = locked(&ALL);
    let all = all.get_or_insert_default();
    if let Some(station) = all.get(common).and_then(Weak::upgrade) {
        return station;
    }
    all.retain(|_, station| station.strong_count() > 0);
    let station = Arc::<Station>::default();
    all.insert(common.into(), Arc::downgrade(&station));
    station
}

async fn work(common: PathBuf, mut source: Source, listeners: Listeners) {
    loop {
        let paths = match &mut source {
            Source::Watched(watch) => match watch.next().await {
                Some(Ok(told)) => told.into_iter().map(|one| one.path).collect(),
                ended => {
                    let error = ended.and_then(Result::err).unwrap_or_else(|| {
                        WatchError::Failed("nobody watches the folder any more".into())
                    });
                    source = Source::looked_at(&common, &error).await;
                    // Something can have changed in between.
                    vec![common.clone()]
                }
            },
            Source::LookedAt(looks) => {
                looks.is_time().await;
                let mut has_news = false;
                for listener in all(&listeners) {
                    has_news |= listener.look();
                }
                with_urgency(Urgency::Background, looks.look(has_news)).await
            }
        };
        if !paths.is_empty() {
            for listener in all(&listeners) {
                listener.tell(paths.iter().cloned());
            }
        }
    }
}

/// Those who still listen.
fn all(listeners: &Listeners) -> Vec<Arc<Listener>> {
    let mut listeners = locked(listeners);
    listeners.retain(|listener| listener.strong_count() > 0);
    listeners.iter().filter_map(Weak::upgrade).collect()
}

impl Source {
    async fn of(common: &Path) -> Self {
        let silent = SILENT.map(|name| common.join(name));
        match watching::watch(common, silent, Precision::Changes).await {
            Ok(watch) => Self::Watched(watch),
            Err(error) => Self::looked_at(common, &error).await,
        }
    }

    async fn looked_at(common: &Path, error: &WatchError) -> Self {
        let folder = common.display();
        tracing::warn!(%folder, %error, "Git's own folder is not watched, but looked at now and then");
        Self::LookedAt(Looks::new(common).await)
    }
}

fn locked<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is a single step, so nothing is half done after a panic.
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    #[tokio::test]
    async fn all_checkouts_of_a_repository_share_one_watch() {
        let base = TestFolder::new();
        let root = std::fs::canonicalize(&base.0).unwrap();
        let path = root.to_str().unwrap();
        commands(path, &["init -q -b main", "commit -q --allow-empty -m a"]).await;
        let common = root.join(".git");
        let side = common.join("worktrees/side");
        let (first, second) = tokio::join!(Notes::of(&common, &common), Notes::of(&side, &common));
        assert!(Arc::ptr_eq(&first._station, &second._station));
        commands(path, &["branch b"]).await;
        let branch = common.join("refs/heads/b");
        for notes in [&first, &second] {
            let heard = async { while !notes.next().await.contains(&branch) {} };
            let heard = tokio::time::timeout(Duration::from_secs(20), heard).await;
            assert!(heard.is_ok(), "nothing was told");
        }

        let work = Arc::downgrade(&first._station);
        drop(first);
        assert!(work.upgrade().is_some());
        drop(second);
        assert!(work.upgrade().is_none());
        let again = Notes::of(&common, &common).await;
        assert_eq!(all(&again._station.listeners).len(), 1);
    }

    #[tokio::test]
    async fn a_look_tells_each_checkout_of_its_own_files() {
        let base = TestFolder::new();
        let own = ["a", "b"].map(|name| base.0.join(name));
        let [a, b] = own.map(|own| {
            std::fs::create_dir(&own).unwrap();
            Listener::new(&own)
        });
        std::fs::write(a.own.join("index"), "").unwrap();
        assert_eq!((a.look(), b.look()), (true, false));
        assert_eq!(*locked(&a.changes), HashSet::from([a.own.join("index")]));
        assert!(!a.look() && locked(&b.changes).is_empty());
    }
}
