use std::collections::HashMap;
use std::fs::Metadata;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use super::command::{Call, Failure};
use super::git;

const ASK: [&str; 5] = [
    "rev-parse",
    "--path-format=absolute",
    "--show-toplevel",
    "--git-dir",
    "--git-common-dir",
];
/// So many folders are remembered.
const MOST: usize = 2000;
/// A file system can give two changes the same time if they come close together.
const SAME_TIME: Duration = Duration::from_secs(2);

/// Where a checkout and its repository are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    pub root: String,
    /// The Git folder of this checkout.
    pub own: String,
    /// The Git folder that all worktrees of the repository share.
    pub common: String,
}

impl Places {
    /// `None` if there is no repository, or one without files.
    pub async fn of(folder: &str) -> Option<Self> {
        Self::read(&git(folder, &ASK).await?)
    }

    /// The same without asking Git again, if nothing changed that can move them.
    pub async fn known(folder: &str) -> Option<Self> {
        if let Some(known) = kept().get(folder).filter(|known| known.is_true()) {
            return Some(known.places.clone());
        }
        let before = SystemTime::now();
        let places = Self::of(folder).await?;
        Known::keep(folder, &places, before);
        Some(places)
    }

    /// With the full name of what is checked out. There is none before the first commit.
    pub async fn with_head(folder: &str) -> Option<(Self, Option<String>)> {
        let before = SystemTime::now();
        let ask = Call::new(folder, &ASK).and(&["--symbolic-full-name", "HEAD"]);
        let (printed, has_head) = match ask.run().await {
            Ok(printed) => (printed.text(), true),
            // It has said the places before it looks for the commit.
            Err(Failure::Refused { printed, .. }) => (printed, false),
            Err(_) => return None,
        };
        let places = Self::read(&printed)?;
        Known::keep(folder, &places, before);
        let head = printed.lines().nth(3).filter(|_| has_head);
        Some((places, head.map(str::to_owned)))
    }

    fn read(printed: &str) -> Option<Self> {
        let mut places = printed.lines().map(str::to_owned);
        Some(Self {
            root: places.next()?,
            own: places.next()?,
            common: places.next()?,
        })
    }

    /// The repository's first folder, if this one is an extra worktree of it.
    pub async fn main_root(&self, folder: &str) -> Option<String> {
        if self.own == self.common {
            return None;
        }
        // Usually the shared folder is `.git` in the first worktree. Git knows the other cases.
        let common = Path::new(&self.common);
        let main = match common.file_name().is_some_and(|name| name == ".git") {
            true => common.parent()?.to_str()?.to_owned(),
            false => {
                let list = git(folder, &["worktree", "list", "--porcelain"]).await?;
                main_worktree(&list, common).unwrap_or_else(|| self.common.clone())
            }
        };
        (main != self.root).then_some(main)
    }
}

/// Where the repository of a folder was, and what that depends on.
struct Known {
    places: Places,
    marks: Vec<(PathBuf, Option<Mark>)>,
}

/// What tells whether a file is still the same. Git writes in its folders all the time, so of a folder only
/// counts which one it is.
#[derive(Debug, PartialEq, Eq)]
struct Mark {
    file: (u64, u64),
    content: Option<(u64, i64, i64, i64, i64)>,
}

impl Known {
    /// `before` is from before Git was asked.
    fn keep(folder: &str, places: &Places, before: SystemTime) {
        let Some(files) = files(folder, places) else {
            return;
        };
        let mut marks = Vec::with_capacity(files.len());
        for file in files {
            let found = std::fs::metadata(&file).ok();
            let is_old = |found: &Metadata| {
                let changed = found.modified().ok();
                found.is_dir() || changed.is_some_and(|at| at + SAME_TIME < before)
            };
            if found.as_ref().is_some_and(|found| !is_old(found)) {
                return;
            }
            marks.push((file, found.as_ref().map(Mark::of)));
        }
        let mut kept = kept();
        if kept.len() >= MOST {
            kept.clear();
        }
        let places = places.clone();
        kept.insert(folder.to_owned(), Self { places, marks });
    }

    fn is_true(&self) -> bool {
        self.marks.iter().all(|(file, mark)| {
            let now = std::fs::metadata(file).ok();
            now.as_ref().map(Mark::of) == *mark
        })
    }
}

impl Mark {
    fn of(found: &Metadata) -> Self {
        let content = || {
            let changed = (found.mtime(), found.mtime_nsec());
            let moved = (found.ctime(), found.ctime_nsec());
            (found.size(), changed.0, changed.1, moved.0, moved.1)
        };
        Self {
            file: (found.dev(), found.ino()),
            content: (!found.is_dir()).then(content),
        }
    }
}

/// Everything that tells Git where the repository is. `None` for a repository that is not around the folder.
fn files(folder: &str, places: &Places) -> Option<Vec<PathBuf>> {
    let real = std::fs::canonicalize(folder).ok()?;
    let root = Path::new(&places.root);
    if !real.starts_with(root) || !root.join(".git").exists() {
        return None;
    }
    let (own, common) = (Path::new(&places.own), Path::new(&places.common));
    let mut files = vec![folder.into()];
    // A new repository between the folder and the root would be the nearer one.
    let up_to_root = real.ancestors().take_while(|at| at.starts_with(root));
    files.extend(up_to_root.map(|at| at.join(".git")));
    files.extend(["HEAD", "commondir", "config.worktree"].map(|name| own.join(name)));
    files.extend(["config", "objects", "refs"].map(|name| common.join(name)));
    // The user's own settings can say which repositories to trust.
    if let Some(home) = std::env::home_dir() {
        files.extend([".gitconfig", ".config/git/config"].map(|name| home.join(name)));
    }
    Some(files)
}

fn kept() -> MutexGuard<'static, HashMap<String, Known>> {
    static ALL: LazyLock<Mutex<HashMap<String, Known>>> = LazyLock::new(Mutex::default);
    // Every change is a single step, so nothing is half done after a panic.
    ALL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The worktree that stands for a repository without files of its own: one inside its folder,
/// best one called `main`, or else the first.
fn main_worktree(list: &str, common: &Path) -> Option<String> {
    let entries = list.split("\n\n");
    let entries = entries.filter(|entry| !entry.lines().any(|line| line == "bare"));
    let paths: Vec<&str> = entries
        .filter_map(|entry| entry.trim_start().lines().next()?.strip_prefix("worktree "))
        .collect();
    let mut inside = paths
        .iter()
        .filter(|path| Path::new(path).starts_with(common));
    let named = inside.clone().find(|path| {
        Path::new(path)
            .file_name()
            .is_some_and(|name| name == "main")
    });
    let found = named.or_else(|| inside.next()).or(paths.first());
    found.map(|path| (*path).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    /// Makes every file old enough to count on its time.
    fn age(folder: &Path) {
        let long_ago = SystemTime::now() - Duration::from_secs(60);
        for name in ["config", "HEAD"] {
            let file = std::fs::File::open(folder.join(".git").join(name)).unwrap();
            file.set_modified(long_ago).unwrap();
        }
    }

    fn is_kept(folder: &str) -> bool {
        kept().get(folder).is_some_and(Known::is_true)
    }

    #[test]
    fn a_worktree_stands_for_a_repository_without_files() {
        let list =
            "worktree /r/x.git\nbare\n\nworktree /elsewhere\nHEAD 1\n\nworktree /r/x.git/a\nHEAD 1";
        let common = Path::new("/r/x.git");
        let main = |list: &str| main_worktree(list, common);
        assert_eq!(main(list).as_deref(), Some("/r/x.git/a"));
        let named = format!("{list}\n\nworktree /r/x.git/main\nHEAD 1");
        assert_eq!(main(&named).as_deref(), Some("/r/x.git/main"));
        assert_eq!(main(&list[..46]).as_deref(), Some("/elsewhere"));
        assert_eq!(main("worktree /r/x.git\nbare"), None);
    }

    #[tokio::test]
    async fn asks_again_once_the_repository_can_be_another_one() {
        let base = TestFolder::new();
        let root = std::fs::canonicalize(&base.0).unwrap();
        let deep = root.join("some/deep");
        std::fs::create_dir_all(&deep).unwrap();
        let (path, deep) = (root.to_str().unwrap(), deep.to_str().unwrap());
        assert_eq!(Places::known(deep).await, None);
        commands(path, &["init -q -b main"]).await;
        // Another change can follow at the same time.
        assert_eq!(Places::known(deep).await.unwrap().root, path);
        assert!(!is_kept(deep));
        age(&root);
        assert_eq!(Places::known(deep).await.unwrap().root, path);
        assert!(is_kept(deep));
        // What Git does all the time changes nothing.
        commands(path, &["commit -q --allow-empty -m one", "branch other"]).await;
        assert!(is_kept(deep));

        let nearer = root.join("some");
        commands(nearer.to_str().unwrap(), &["init -q -b main"]).await;
        assert!(!is_kept(deep));
        let found = Places::known(deep).await.unwrap();
        assert_eq!(Path::new(&found.root), nearer);
        std::fs::remove_dir_all(nearer.join(".git")).unwrap();
        assert_eq!(Places::known(deep).await.unwrap().root, path);

        age(&root);
        Places::known(deep).await.unwrap();
        assert!(is_kept(deep));
        commands(path, &["config core.worktree /"]).await;
        assert!(!is_kept(deep));
        assert_eq!(Places::known(deep).await, Places::of(deep).await);
    }

    #[tokio::test]
    async fn finds_what_is_checked_out_with_the_same_command() {
        let base = TestFolder::new();
        let path = base.0.to_str().unwrap();
        assert_eq!(Places::with_head(path).await, None);
        commands(path, &["init -q -b main"]).await;
        let places = Places::of(path).await.unwrap();
        let head = async || Places::with_head(path).await.unwrap();
        assert_eq!(head().await, (places.clone(), None));
        commands(path, &["commit -q --allow-empty -m one"]).await;
        let main = Some("refs/heads/main".into());
        assert_eq!(head().await, (places.clone(), main));
        commands(path, &["switch -q --detach"]).await;
        assert_eq!(head().await, (places, Some("HEAD".into())));
    }
}
