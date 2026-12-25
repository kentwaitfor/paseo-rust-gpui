//! Deletes worktrees that Paseo made, and tells what would be lost with them.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use paseo_core::git::{NOTE, Worktree};
use serde_json::Value;

use super::command::{Call, Failure, run};
use super::worktrees::real;
use super::{Places, git};

/// Deleting is tried again after each of these, because something may still write there.
const PAUSES: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_millis(100),
    Duration::from_millis(300),
    Duration::from_millis(700),
    Duration::from_millis(1500),
];
/// Only so many new files are counted by their lines, and only up to this size.
const MOST_FILES: usize = 500;
const LARGEST: u64 = 512 * 1024;
/// How Git refuses to delete a worktree with other repositories in it, even if nothing would be lost.
const HAS_SUBMODULES: &str =
    "\nfatal: working trees containing submodules cannot be moved or removed";

/// Why a worktree is still there. The texts are Paseo's, because clients show them.
#[derive(Debug, thiserror::Error)]
pub enum NotRemoved {
    #[error("Refusing to delete non-Paseo worktree")]
    NotOurs,
    #[error("Git could not check the worktree for uncommitted changes.")]
    Unknown,
    #[error("The worktree has uncommitted changes.")]
    Changed,
    #[error("Refusing to delete worktree {root}: contains nested Git worktree {inner}")]
    Nested { root: String, inner: String },
    #[error(transparent)]
    Git(#[from] Failure),
    #[error(transparent)]
    System(#[from] io::Error),
}

/// What nobody could get back after a worktree is deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loss {
    pub files: usize,
    pub additions: usize,
    pub deletions: usize,
}

/// What has not been committed in a worktree. `None` if that is nothing.
pub async fn loss(root: &str) -> Result<Option<Loss>, NotRemoved> {
    if !Path::new(root).exists() {
        return Ok(None);
    }
    let printed = status(root, &["-z"]).await?;
    let mut parts = printed.split('\0');
    let (mut files, mut new) = (0, Vec::new());
    while let Some(part) = parts.next() {
        let Some((kind, path)) = part.split_at_checked(3) else {
            continue;
        };
        files += 1;
        if kind == "?? " {
            new.push(path.to_owned());
        }
        if kind.contains(['R', 'C']) {
            // The old name of the file.
            parts.next();
        }
    }
    if files == 0 {
        return Ok(None);
    }
    let folder = PathBuf::from(root);
    let count = tokio::task::spawn_blocking(move || {
        let new = new.iter().take(MOST_FILES);
        new.map(|path| lines(&folder.join(path))).sum::<usize>()
    });
    let changed = async {
        match diff(root, &["HEAD"]).await {
            Some(changed) => changed,
            // Without a commit there is only what waits for the first one.
            None => {
                let (one, other) = tokio::join!(diff(root, &["--cached"]), diff(root, &[]));
                let (one, other) = (one.unwrap_or_default(), other.unwrap_or_default());
                (one.0 + other.0, one.1 + other.1)
            }
        }
    };
    let (new, (additions, deletions)) = tokio::join!(count, changed);
    Ok(Some(Loss {
        files,
        additions: additions + new.unwrap_or_default(),
        deletions,
    }))
}

async fn status(root: &str, also: &[&str]) -> Result<String, NotRemoved> {
    // Git would answer for a repository around this folder.
    if !Path::new(root).join(".git").exists() {
        return Err(NotRemoved::Unknown);
    }
    let args = [
        "status",
        "--porcelain",
        "--untracked-files=all",
        "--ignore-submodules=none",
    ];
    let status = Call::new(root, &args).and(also).in_english().run().await;
    let whole = status.and_then(|printed| printed.whole("status"));
    whole.map_err(|_| NotRemoved::Unknown)
}

/// How many lines came and went.
async fn diff(root: &str, what: &[&str]) -> Option<(usize, usize)> {
    let diff = Call::new(root, &["diff", "--shortstat"]).and(what);
    let printed = diff.in_english().run().await.ok()?.text();
    let count = |word: &str| {
        let mut parts = printed.split(',').map(str::trim);
        let part = parts.find(|part| part.contains(word))?;
        part.split(' ').next()?.parse().ok()
    };
    Some((
        count("insertion").unwrap_or(0),
        count("deletion").unwrap_or(0),
    ))
}

fn lines(path: &Path) -> usize {
    // A link counts like the file behind it, as in Paseo.
    let is_text = std::fs::metadata(path).is_ok_and(|it| it.is_file() && it.len() <= LARGEST);
    let bytes = is_text.then(|| std::fs::read(path).ok()).flatten();
    let bytes = bytes.filter(|bytes| !bytes.is_empty() && !bytes.contains(&0));
    let Some(bytes) = bytes else {
        return 0;
    };
    let ends = bytes.iter().filter(|&&byte| byte == b'\n').count();
    ends + usize::from(bytes.last() != Some(&b'\n'))
}

/// What a checkout is at: the full name of its branch, or a commit.
pub async fn head(root: &str) -> Option<String> {
    if !Path::new(root).join(".git").exists() {
        return None;
    }
    let branch = ["symbolic-ref", "--quiet", "HEAD"];
    let branch = Call::new(root, &branch).also_fine(1).run().await.ok()?;
    match branch.text().trim() {
        "" => commit(root).await,
        branch => Some(branch.to_owned()),
    }
}

async fn commit(root: &str) -> Option<String> {
    if !Path::new(root).join(".git").exists() {
        return None;
    }
    git(root, &["rev-parse", "--verify", "HEAD^{commit}"]).await
}

/// The branch of a checkout, also if it has no commit yet.
pub async fn shown_branch(root: &str) -> Option<String> {
    let branch = git(root, &["branch", "--show-current"]).await;
    branch.filter(|branch| !branch.is_empty())
}

/// The branch of a worktree, or else the name of its folder.
pub async fn branch_or_folder(root: &str) -> String {
    shown_branch(root).await.unwrap_or_else(|| {
        let name = Path::new(root).file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    })
}

/// What Paseo wrote down about a worktree.
pub async fn note_of(root: &str) -> Option<Value> {
    let own = git(root, &["rev-parse", "--absolute-git-dir"]).await?;
    let text = tokio::fs::read(Path::new(&own).join(NOTE)).await.ok()?;
    serde_json::from_slice(&text).ok()
}

/// Makes sure that Git never cleans up the last commit of a worktree, also if no branch has it.
pub(super) async fn keep_commit(root: &str) -> Result<(), Failure> {
    if let Some(commit) = commit(root).await {
        let name = format!("refs/paseo/kept-commits/{commit}");
        let keep = Call::new(root, &["update-ref", &name, &commit]);
        keep.changes().run().await?;
    }
    Ok(())
}

/// Deletes the worktree at `root`, which has to be one that the daemon wrote down as its own. Its last commit
/// stays. Without `force`, it stays too if anything in it is not committed.
///
/// If somebody put a link where the worktree was, the folder behind it is deleted and the link stays. Paseo does so,
/// and the port copies it on purpose, even for a link to the repository itself or to a folder above it (issue 312).
pub async fn remove(repository: &str, root: &str, force: bool) -> Result<(), NotRemoved> {
    let root = &real(root);
    let is_there = Path::new(root).exists();
    if is_there {
        let (ours, there) = tokio::join!(Places::of(repository), Places::of(root));
        if let (Some(ours), Some(there)) = (ours, there)
            && real(&ours.common) != real(&there.common)
        {
            return Err(NotRemoved::NotOurs);
        }
        if !force && !status(root, &[]).await?.is_empty() {
            return Err(NotRemoved::Changed);
        }
        keep_commit(root).await?;
    }
    match force {
        true => Ok(erase(repository, root).await?),
        false if is_there => remove_clean(repository, root).await,
        false => Ok(()),
    }
}

/// Deletes a worktree with everything in it.
pub(super) async fn erase(repository: &str, root: &str) -> io::Result<()> {
    let remove = ["worktree", "remove", root, "--force"];
    // It can fail after it deleted a part, so the folder counts and not the answer.
    let _ = Call::new(repository, &remove).changes().run().await;
    let mut deleted = Ok(());
    for pause in PAUSES {
        tokio::time::sleep(pause).await;
        // Links in there are deleted, and not what is behind them.
        deleted = match tokio::fs::remove_dir_all(root).await {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
        if deleted.is_ok() {
            break;
        }
    }
    deleted?;
    let prune = Call::new(repository, &["worktree", "prune"]).changes();
    let _ = prune.run().await;
    Ok(())
}

/// Lets Git delete a worktree, which it only does if nothing is lost.
async fn remove_clean(repository: &str, root: &str) -> Result<(), NotRemoved> {
    let remove = Call::new(repository, &["worktree", "remove", root]);
    let Err(error) = remove.changes().in_english().run().await else {
        return Ok(());
    };
    if error.to_string().ends_with(HAS_SUBMODULES) {
        let folder = root.to_owned();
        let inner = tokio::task::spawn_blocking(move || repositories_in(Path::new(&folder)));
        for inner in inner.await.map_err(io::Error::other)?? {
            if is_worktree(&inner).await {
                let root = root.to_owned();
                return Err(NotRemoved::Nested { root, inner });
            }
        }
        // Somebody may have worked there meanwhile.
        if !status(root, &[]).await?.is_empty() {
            return Err(NotRemoved::Changed);
        }
        let remove = Call::new(repository, &["worktree", "remove", "--force", root]);
        remove.changes().run().await?;
        return Ok(());
    }
    // Git can forget the worktree and still fail. Then only an empty folder goes, and what is left in it stays.
    let list = run(repository, &["worktree", "list", "--porcelain", "-z"]).await;
    let is_known = list.map_or(true, |list| {
        let list = Worktree::read(&list.text());
        list.iter().any(|one| real(&one.path) == root)
    });
    if is_known || tokio::fs::remove_dir(root).await.is_err() {
        return Err(error.into());
    }
    Ok(())
}

/// The folders below `root` that have a file named `.git`, as worktrees and submodules do.
fn repositories_in(root: &Path) -> io::Result<Vec<String>> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            let is_folder = entry.file_type()?.is_dir();
            if entry.file_name() != ".git" {
                if is_folder {
                    folders.push(entry.path());
                }
            } else if !is_folder && folder != root {
                found.push(folder.to_string_lossy().into_owned());
            }
        }
    }
    Ok(found)
}

/// A worktree shares the Git folder of its repository. A submodule has one of its own.
async fn is_worktree(folder: &str) -> bool {
    let places = Places::of(folder).await;
    places.is_some_and(|places| places.own != places.common)
}
