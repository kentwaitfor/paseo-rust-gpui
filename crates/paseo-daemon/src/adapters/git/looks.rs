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
    own: PathBuf,
    common: PathBuf,
    seen: Seen,
    pause: Duration,
    at: Instant,
}

/// What each path was like: a file on the disk, or what a branch points to.
type Seen = BTreeMap<PathBuf, String>;

impl Looks {
    pub async fn new(own: &Path, common: &Path) -> Self {
        Self {
            own: own.into(),
            common: common.into(),
            seen: see(own, common, &Seen::new()).await,
            pause: PAUSE.0,
            at: Instant::now() + PAUSE.0,
        }
    }

    pub async fn is_time(&self) {
        sleep_until(self.at).await;
    }

    /// The paths that are not as they were the last time. A branch has the path that it would have in a
    /// file of its own.
    pub async fn look(&mut self) -> Vec<PathBuf> {
        let now = see(&self.own, &self.common, &self.seen).await;
        let gone = self.seen.keys().filter(|path| !now.contains_key(*path));
        let new = now.iter();
        let new = new.filter(|(path, like)| self.seen.get(*path) != Some(like));
        let changed: Vec<PathBuf> = new.map(|(path, _)| path).chain(gone).cloned().collect();
        self.seen = now;
        self.pause = match changed.is_empty() {
            true => (self.pause * 2).min(PAUSE.1),
            false => PAUSE.0,
        };
        self.at = Instant::now() + self.pause;
        changed
    }
}

/// `before` stays for the branches if Git cannot list them now.
async fn see(own: &Path, common: &Path, before: &Seen) -> Seen {
    let own_files = OWN.iter().map(|name| own.join(name));
    let files = own_files.chain(SHARED.iter().map(|name| common.join(name)));
    let mut seen: Seen = files
        .filter_map(|path| Some((path.clone(), like(&path)?)))
        .collect();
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
        let mut looks = Looks::new(&own, &own).await;
        assert!(looks.look().await.is_empty());
        assert_eq!(looks.pause, PAUSE.0 * 2);

        // Git keeps both in one file now, but they are what they were.
        commands(path, &["pack-refs --all"]).await;
        assert!(looks.look().await.is_empty());
        commands(path, &["branch -D b", "branch c", "config a.b c"]).await;
        let changed = looks.look().await;
        assert_eq!(
            changed,
            ["config", "refs/heads/c", "refs/heads/b"].map(|name| own.join(name))
        );
        assert_eq!(looks.pause, PAUSE.0);
    }
}
