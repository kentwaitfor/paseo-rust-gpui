//! Finds out what changed in Git's own folder when that cannot be watched.

use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::time::{Instant, sleep_until};

use super::command::run;

/// How long to wait before the next look. It becomes longer while nothing changes.
const PAUSE: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(60));

/// Files in the Git folder of a checkout.
const OWN: [&str; 4] = ["HEAD", "index", "config.worktree", "paseo/worktree.json"];
/// Files in the folder that all worktrees share.
const SHARED: [&str; 2] = ["config", "info/attributes"];

pub struct Looks {
    common: PathBuf,
    seen: Seen,
    pause: Duration,
    at: Instant,
}

/// What each path was like: a file on the disk, or what a branch points to.
pub type Seen = BTreeMap<PathBuf, String>;

/// What the files in the Git folder of a checkout are like now.
pub fn own_files(own: &Path) -> Seen {
    files(own, &OWN)
}

impl Looks {
    pub async fn new(common: &Path) -> Self {
        Self {
            common: common.into(),
            seen: see(common, &Seen::new()).await,
            pause: PAUSE.0,
            at: Instant::now() + PAUSE.0,
        }
    }

    pub async fn is_time(&self) {
        sleep_until(self.at).await;
    }

    /// The paths that are not as they were the last time. A branch has the path that it would have in a
    /// file of its own. `has_news` says that something else changed, too.
    pub async fn look(&mut self, has_news: bool) -> Vec<PathBuf> {
        let now = see(&self.common, &self.seen).await;
        let changed = changes(&self.seen, &now);
        self.seen = now;
        self.pause = match changed.is_empty() && !has_news {
            true => (self.pause * 2).min(PAUSE.1),
            false => PAUSE.0,
        };
        self.at = Instant::now() + self.pause;
        changed
    }
}

/// The paths that are not in both, or not the same.
pub fn changes(before: &Seen, now: &Seen) -> Vec<PathBuf> {
    let gone = before.keys().filter(|path| !now.contains_key(*path));
    let new = now.iter();
    let new = new.filter(|(path, like)| before.get(*path) != Some(like));
    new.map(|(path, _)| path).chain(gone).cloned().collect()
}

fn files(folder: &Path, names: &[&str]) -> Seen {
    let paths = names.iter().map(|name| folder.join(name));
    paths
        .filter_map(|path| Some((path.clone(), like(&path)?)))
        .collect()
}

/// `before` stays for the branches if Git cannot list them now.
async fn see(common: &Path, before: &Seen) -> Seen {
    let mut seen = files(common, &SHARED);
    // Older versions of Git refuse to work inside of a Git folder that nobody named.
    let list = [
        "--git-dir=.",
        "for-each-ref",
        "--format=%(objectname) %(symref) %(refname)",
    ];
    match run(&common.to_string_lossy(), &list).await {
        Ok(list) => seen.extend(list.text().lines().filter_map(|line| {
            let (like, name) = line.rsplit_once(' ')?;
            Some((common.join(name), like.to_owned()))
        })),
        Err(error) => {
            let folder = common.display();
            tracing::warn!(%folder, %error, "cannot tell which branches changed");
            let refs = common.join("refs");
            let before = before.iter().filter(|(path, _)| path.starts_with(&refs));
            seen.extend(before.map(|(path, like)| (path.clone(), like.clone())));
        }
    }
    seen
}

/// `None` if there is no such file.
fn like(path: &Path) -> Option<String> {
    let about = std::fs::metadata(path).ok()?;
    let changed = (
        about.mtime(),
        about.mtime_nsec(),
        about.ctime(),
        about.ctime_nsec(),
    );
    Some(format!("{} {} {changed:?}", about.ino(), about.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    #[tokio::test]
    async fn finds_branches_and_files_that_changed() {
        let base = TestFolder::new();
        let path = base.0.to_str().unwrap();
        commands(
            path,
            &[
                "init -q -b main",
                "commit -q --allow-empty -m a",
                "branch b",
            ],
        )
        .await;
        let own = base.0.join(".git");
        let mut looks = Looks::new(&own).await;
        assert!(looks.look(false).await.is_empty());
        assert_eq!(looks.pause, PAUSE.0 * 2);

        // Git keeps both in one file now, but they are what they were.
        commands(path, &["pack-refs --all"]).await;
        assert!(looks.look(false).await.is_empty());
        commands(path, &["branch -D b", "branch c", "config a.b c"]).await;
        let changed = looks.look(false).await;
        assert_eq!(
            changed,
            ["config", "refs/heads/c", "refs/heads/b"].map(|name| own.join(name))
        );
        assert_eq!(looks.pause, PAUSE.0);
    }
}
