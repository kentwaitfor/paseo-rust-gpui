//! Tells when a checkout may not be as before.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use paseo_core::git::{Followed, SILENT};
use tokio::time::Instant;

use super::looks::Looks;
use super::{Places, ignored};
use crate::adapters::watching::{self, Precision, Watch, WatchError};

/// A change counts once nothing has changed for this long.
const QUIET: Duration = Duration::from_secs(1);
/// How soon Git is asked which folders it ignores, when there may be new ones.
const SOON: Duration = Duration::from_millis(300);

/// A checkout that is watched until this is dropped.
pub struct Watched {
    root: PathBuf,
    /// The Git folder of this checkout.
    own: PathBuf,
    /// The Git folder that all worktrees of the repository share.
    common: PathBuf,
    files: Watch,
    /// What Git writes for itself.
    notes: Notes,
    /// Folders that had changes.
    known: HashSet<PathBuf>,
    /// When to ask Git again which folders it ignores.
    ask_at: Option<Instant>,
    /// What changed, and when it has been quiet for long enough.
    told: Option<(Told, Instant)>,
    quiet: Duration,
}

/// How to hear of what Git writes for itself.
enum Notes {
    Watched(Watch),
    /// There are more folders than the system can watch, as with thousands of branches.
    LookedAt(Looks),
}

/// What changed in a checkout. Each one says that the ones before it may have changed, too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Told {
    Files,
    /// What the user has added for the next commit.
    Index,
    /// Commits, branches or settings.
    Notes,
}

#[derive(Debug, thiserror::Error)]
pub enum NotWatched {
    #[error("there is no repository")]
    NoRepository,
    #[error("{0}")]
    Watch(#[from] WatchError),
}

pub async fn watch(folder: &str) -> Result<Watched, NotWatched> {
    let places = Places::of(folder).await.ok_or(NotWatched::NoRepository)?;
    // The system tells of changes with real paths.
    let real = |path: String| std::fs::canonicalize(&path).unwrap_or_else(|_| path.into());
    let (root, own, common) = (real(places.root), real(places.own), real(places.common));
    let silent = SILENT.map(|name| common.join(name));
    let files = watching::watch(&root, left_out(&root).await, Precision::Changes);
    let notes = watching::watch(&common, silent, Precision::Changes);
    let (files, notes) = tokio::join!(files, notes);
    let files = files?;
    let notes = match notes {
        Ok(notes) => Notes::Watched(notes),
        Err(error) => look(&own, &common, &error).await,
    };
    Ok(Watched {
        root,
        own,
        common,
        files,
        notes,
        known: HashSet::new(),
        ask_at: None,
        told: None,
        quiet: QUIET,
    })
}

async fn look(own: &Path, common: &Path, error: &WatchError) -> Notes {
    let folder = common.display();
    tracing::warn!(%folder, %error, "Git's own folder is not watched, but looked at now and then");
    Notes::LookedAt(Looks::new(own, common).await)
}

/// What says nothing about the files of a checkout: Git's own folder and those that it ignores.
async fn left_out(root: &Path) -> Vec<PathBuf> {
    let ignored = ignored(&root.to_string_lossy()).await.into_iter();
    let folders = ignored.filter(|path| path.ends_with('/'));
    let folders = folders.map(|path| root.join(path.trim_end_matches('/')));
    folders.chain([root.join(".git")]).collect()
}

impl Watched {
    /// Tells of a change after this time without another one.
    pub fn after(mut self, quiet: Duration) -> Self {
        self.quiet = quiet;
        self
    }

    /// Returns when something has changed and it is quiet again. After an error, the checkout is not
    /// watched any more. Dropping the future loses nothing.
    pub async fn changed(&mut self, followed: &Followed) -> Result<Told, WatchError> {
        loop {
            tokio::select! {
                told = self.files.next() => {
                    if self.has_news(told.ok_or_else(ended)??.into_iter().map(|one| one.path)) {
                        self.note(Told::Files);
                    }
                }
                told = self.notes.next() => {
                    let paths = match (told, &mut self.notes) {
                        (Some(Ok(paths)), _) => paths,
                        (None, Notes::LookedAt(looks)) => looks.look().await,
                        (told, _) => {
                            let error = told.and_then(Result::err).unwrap_or_else(ended);
                            self.notes = look(&self.own, &self.common, &error).await;
                            // Something can have changed in between.
                            self.note(Told::Notes);
                            continue;
                        }
                    };
                    let told = paths.iter().filter(|path| self.is_told_by(followed, path));
                    let index = self.own.join("index");
                    let told = told.map(|path| if *path == index { Told::Index } else { Told::Notes });
                    if let Some(told) = told.max() {
                        self.note(told);
                    }
                }
                () = at(self.ask_at) => {
                    self.files.ignore(left_out(&self.root).await).await?;
                    self.ask_at = None;
                }
                () = at(self.told.map(|(_, at)| at)) => {
                    if let Some((told, _)) = self.told.take() {
                        return Ok(told);
                    }
                }
            }
        }
    }

    fn note(&mut self, told: Told) {
        let before = self.told.map_or(told, |(before, _)| before);
        self.told = Some((told.max(before), Instant::now() + self.quiet));
    }

    /// Whether files of the checkout changed. Notes when there may be new folders that Git ignores.
    fn has_news(&mut self, paths: impl Iterator<Item = PathBuf>) -> bool {
        let mut has_news = false;
        for path in paths {
            has_news = true;
            let has_rules = path.file_name().is_some_and(|name| name == ".gitignore");
            // The system lost count if it tells of the root itself.
            let is_new = path == self.root || (path.is_dir() && self.known.insert(path));
            if has_rules || is_new {
                self.ask_at.get_or_insert_with(|| Instant::now() + SOON);
            }
        }
        has_news
    }

    fn is_told_by(&self, followed: &Followed, path: &Path) -> bool {
        let is_first = self.own == self.common;
        if !is_first && let Ok(path) = path.strip_prefix(&self.own) {
            return Followed::is_told_by_own(&path.to_string_lossy());
        }
        match path.strip_prefix(&self.common) {
            // The files in a new folder are told one by one.
            Ok(short) if short.starts_with("refs") && path.is_dir() => false,
            Ok(path) if path != Path::new("") => {
                followed.is_told_by_shared(&path.to_string_lossy(), is_first)
            }
            // The system lost count.
            _ => true,
        }
    }
}

impl Notes {
    /// The paths that changed. `None` if it is time to look. Dropping the future loses nothing.
    async fn next(&self) -> Option<Result<Vec<PathBuf>, WatchError>> {
        match self {
            Self::Watched(watch) => {
                let told = watch.next().await.unwrap_or_else(|| Err(ended()));
                Some(told.map(|told| told.into_iter().map(|one| one.path).collect()))
            }
            Self::LookedAt(looks) => {
                looks.is_time().await;
                None
            }
        }
    }
}

fn ended() -> WatchError {
    WatchError::Failed("nobody watches the folder any more".into())
}

async fn at(time: Option<Instant>) {
    match time {
        Some(time) => tokio::time::sleep_until(time).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    const LONG: Duration = Duration::from_secs(20);
    /// Longer than the wait before Git is asked again.
    const A_WHILE: Duration = Duration::from_millis(600);

    async fn hears(watched: &mut Watched, followed: &Followed) {
        let changed = tokio::time::timeout(LONG, watched.changed(followed)).await;
        changed.expect("nothing was told").unwrap();
    }

    /// Takes what is told of earlier changes.
    async fn settle(watched: &mut Watched, followed: &Followed) {
        while tokio::time::timeout(A_WHILE, watched.changed(followed))
            .await
            .is_ok()
        {}
    }

    async fn hears_nothing(watched: &mut Watched, followed: &Followed) {
        let changed = tokio::time::timeout(A_WHILE, watched.changed(followed)).await;
        assert!(changed.is_err(), "something was told");
    }

    #[tokio::test]
    async fn tells_of_changes_in_files_and_branches() {
        let base = TestFolder::new();
        let main = base.0.join("main");
        std::fs::create_dir_all(main.join("built")).unwrap();
        let path = main.to_str().unwrap();
        std::fs::write(main.join(".gitignore"), "built/\nlater/\n").unwrap();
        std::fs::write(main.join("built/old"), "").unwrap();
        commands(path, &["init -q -b main", "add .", "commit -q -m a"]).await;
        let side = base.0.join("side");
        let add = format!("worktree add -q -b side {}", side.display());
        commands(path, &[&add]).await;

        let upstream = paseo_core::git::Upstream::None;
        let on = |branch| Followed::new(Some(branch), ["refs/heads/main"], &upstream);
        let mut first = watch(path).await.unwrap();
        let mut second = watch(side.to_str().unwrap()).await.unwrap();
        for watched in [&mut first, &mut second] {
            watched.quiet = Duration::from_millis(200);
        }
        settle(&mut first, &on("main")).await;
        settle(&mut second, &on("side")).await;

        std::fs::write(main.join("built/new"), "").unwrap();
        hears_nothing(&mut first, &on("main")).await;
        std::fs::write(main.join("new"), "").unwrap();
        hears(&mut first, &on("main")).await;
        // Git ignores this folder, but nobody knew that it would come.
        std::fs::create_dir(main.join("later")).unwrap();
        hears(&mut first, &on("main")).await;
        settle(&mut first, &on("main")).await;
        std::fs::write(main.join("later/file"), "").unwrap();
        hears_nothing(&mut first, &on("main")).await;
        hears_nothing(&mut second, &on("side")).await;

        commands(side.to_str().unwrap(), &["commit -q --allow-empty -m b"]).await;
        hears(&mut second, &on("side")).await;
        hears_nothing(&mut first, &on("main")).await;
        commands(path, &["add new"]).await;
        hears(&mut first, &on("main")).await;
        hears_nothing(&mut second, &on("side")).await;
        settle(&mut second, &on("side")).await;
        // The first branch of a remote comes with a new folder.
        commands(path, &["update-ref refs/remotes/origin/other HEAD"]).await;
        hears_nothing(&mut second, &on("side")).await;
        commands(path, &["update-ref refs/remotes/other/side HEAD"]).await;
        hears(&mut second, &on("side")).await;
        settle(&mut second, &on("side")).await;
        // This is what the other one is compared with.
        commands(path, &["commit -q -m c"]).await;
        hears(&mut second, &on("side")).await;
    }

    #[tokio::test]
    async fn files_are_still_watched_if_the_branches_are_too_many() {
        let base = TestFolder::new();
        let path = base.0.to_str().unwrap();
        commands(path, &["init -q -b main", "commit -q --allow-empty -m a"]).await;
        let mut watched = watch(path).await.unwrap().after(Duration::from_millis(100));
        watched.notes = look(&watched.own, &watched.common, &ended()).await;
        settle(&mut watched, &Followed::All).await;
        std::fs::write(base.0.join("new"), "").unwrap();
        let soon = tokio::time::timeout(Duration::from_secs(3), watched.changed(&Followed::All));
        assert_eq!(soon.await.unwrap().unwrap(), Told::Files);
        commands(path, &["branch b"]).await;
        let later = tokio::time::timeout(LONG, watched.changed(&Followed::All));
        assert_eq!(later.await.unwrap().unwrap(), Told::Notes);
    }

    #[tokio::test]
    async fn a_folder_without_a_repository_is_not_watched() {
        let base = TestFolder::new();
        let refused = watch(base.0.to_str().unwrap()).await;
        assert!(matches!(refused, Err(NotWatched::NoRepository)));
    }
}
