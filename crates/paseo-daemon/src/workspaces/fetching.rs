//! Fetches from `origin` for as long as a workspace of the repository is watched.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use paseo_core::git::{Fetched, Fetching, Next, Urgency};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep_until};

use super::Directory;
use crate::adapters::git;

/// The repositories that are fetched, by the Git folder that all their worktrees share.
type Repositories = Arc<Mutex<HashMap<PathBuf, Repository>>>;

#[derive(Default)]
pub(super) struct Fetches(Repositories);

struct Repository {
    /// The watched folders. Git runs in the first one.
    folders: Vec<String>,
    fetching: Fetching,
    news: Arc<Notify>,
}

/// The repository around a folder is fetched until this is dropped.
pub struct Kept {
    repositories: Repositories,
    shared: PathBuf,
    folder: String,
    remote: Option<String>,
}

impl Directory {
    /// Fetches now and again and again, if the repository has a remote. `shared` is the Git folder
    /// that all worktrees share.
    pub fn keep_fetched(&self, folder: &str, shared: PathBuf, remote: Option<&str>) -> Kept {
        let kept = Kept {
            repositories: Arc::clone(&self.fetches.0),
            shared,
            folder: folder.to_owned(),
            remote: remote.map(str::to_owned),
        };
        let mut all = locked(&self.fetches.0);
        let folders = match all.get_mut(&kept.shared) {
            Some(repository) => &mut repository.folders,
            None => {
                let news = Arc::new(Notify::new());
                let repository = Repository {
                    folders: vec![],
                    fetching: Fetching::new(remote),
                    news: Arc::clone(&news),
                };
                let work = Work {
                    repositories: Arc::clone(&self.fetches.0),
                    shared: kept.shared.clone(),
                    news,
                };
                tokio::spawn(work.run());
                let new = all.entry(kept.shared.clone()).insert_entry(repository);
                &mut new.into_mut().folders
            }
        };
        folders.push(folder.to_owned());
        drop(all);
        kept
    }

    /// Somebody did something in this folder, so a fetch that failed is tried again.
    pub(super) fn fetch_may_work(&self, folder: &str) {
        for repository in locked(&self.fetches.0).values_mut() {
            if repository.folders.iter().any(|one| one == folder) {
                repository.fetching.may_work_now();
                repository.news.notify_one();
            }
        }
    }
}

impl Kept {
    /// The remote, as the folder says now.
    pub fn has_remote(&mut self, remote: Option<&str>) {
        // Worktrees can have settings of their own, so only a change counts.
        if self.remote.as_deref() == remote {
            return;
        }
        self.remote = remote.map(str::to_owned);
        if let Some(repository) = locked(&self.repositories).get_mut(&self.shared) {
            repository.fetching.moved(remote);
            repository.news.notify_one();
        }
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let mut all = locked(&self.repositories);
        let Some(repository) = all.get_mut(&self.shared) else {
            return;
        };
        let folders = &mut repository.folders;
        if let Some(at) = folders.iter().position(|one| *one == self.folder) {
            folders.remove(at);
        }
        if folders.is_empty() {
            repository.news.notify_one();
            all.remove(&self.shared);
        }
    }
}

/// The fetches of one repository, one after another.
struct Work {
    repositories: Repositories,
    shared: PathBuf,
    news: Arc<Notify>,
}

impl Work {
    /// Runs until nobody keeps the repository. A fetch that runs then still comes to its end.
    async fn run(self) {
        let mut ended = Instant::now();
        while let Some((next, folder)) = self.begin() {
            match next {
                Next::Fetch => {
                    let how = git::with_urgency(Urgency::Background, fetch(&folder)).await;
                    ended = Instant::now();
                    self.note(|fetching| fetching.ended(how));
                }
                Next::Rest(time) => tokio::select! {
                    () = sleep_until(ended + time) => self.note(Fetching::rested),
                    () = self.news.notified() => {}
                },
                Next::Wait => self.news.notified().await,
            }
        }
    }

    /// What to do next, and where.
    fn begin(&self) -> Option<(Next, String)> {
        let mut all = locked(&self.repositories);
        let repository = self.own(&mut all)?;
        let next = repository.fetching.next();
        if next == Next::Fetch {
            repository.fetching.began();
        }
        Some((next, repository.folders.first()?.clone()))
    }

    fn note(&self, what: impl FnOnce(&mut Fetching)) {
        if let Some(repository) = self.own(&mut locked(&self.repositories)) {
            what(&mut repository.fetching);
        }
    }

    /// `None` if nobody keeps it any more. Then somebody can already keep it anew.
    fn own<'a>(&self, all: &'a mut HashMap<PathBuf, Repository>) -> Option<&'a mut Repository> {
        let repository = all.get_mut(&self.shared)?;
        Arc::ptr_eq(&repository.news, &self.news).then_some(repository)
    }
}

async fn fetch(folder: &str) -> Fetched {
    let Err(error) = git::fetch(folder).await else {
        return Fetched::Done;
    };
    let how = Fetched::of(Some(&error.to_string()));
    match how {
        Fetched::Refused => tracing::warn!(folder, %error, "a remote wants the user to sign in"),
        _ => tracing::warn!(folder, %error, "cannot fetch, and will try again later"),
    }
    how
}

fn locked(
    all: &Mutex<HashMap<PathBuf, Repository>>,
) -> MutexGuard<'_, HashMap<PathBuf, Repository>> {
    // Every change is a single step, so the map is whole after a panic.
    all.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;
    use crate::updates::Updates;

    const LONG: Duration = Duration::from_secs(20);

    #[tokio::test]
    async fn a_repository_is_fetched_while_a_folder_of_it_is_kept() {
        let base = TestFolder::new();
        let path = |below: &str| base.0.join(below).to_str().unwrap().to_owned();
        commands(&path(""), &["init -q -b main other", "init -q -b main own"]).await;
        let commit = "commit -q --allow-empty -m a";
        commands(&path("other"), &[commit]).await;
        commands(&path("own"), &[commit, "remote add origin ../other"]).await;
        let home = base.0.join("home");
        let updates = Arc::new(Updates::default());
        let workspaces = Directory::load(&home, "s".into(), home.clone(), updates).unwrap();
        let shared = git::shared_folder(&path("own")).await.unwrap();
        let there = shared.join("refs/remotes/origin/main");
        let comes = async |file: &PathBuf| {
            let wait = async {
                while !file.exists() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            };
            tokio::time::timeout(LONG, wait)
                .await
                .expect("it never came");
        };

        let keep = |remote| workspaces.keep_fetched(&path("own"), shared.clone(), remote);
        let mut first = keep(None);
        let second = keep(None);
        assert_eq!(locked(&workspaces.fetches.0).len(), 1);
        assert!(!there.exists());
        first.has_remote(Some("../other"));
        comes(&there).await;
        commands(&path("other"), &["branch next"]).await;
        first.has_remote(Some("../another"));
        comes(&shared.join("refs/remotes/origin/next")).await;
        drop(first);
        assert_eq!(locked(&workspaces.fetches.0).len(), 1);
        drop(second);
        assert!(locked(&workspaces.fetches.0).is_empty());
    }
}
