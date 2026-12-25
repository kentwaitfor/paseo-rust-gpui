use std::path::Path;

use jiff::Timestamp;
use paseo_core::git::Worktree;

use super::command::{Failure, run};

/// A folder of a repository, as it is on the disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub worktree: Worktree,
    pub created_at: String,
    /// Somebody asked about a folder in this one.
    pub is_here: bool,
}

/// All folders of the repository around `folder` that can be used, the first one first.
pub async fn worktrees(folder: &str) -> Result<Vec<Place>, Failure> {
    let list = run(folder, &["worktree", "list", "--porcelain", "-z"]).await?;
    let here = run(folder, &["rev-parse", "--show-toplevel"]).await?.text();
    let here = real(here.trim_end_matches('\n'));
    let known = Worktree::read(&list.text()).into_iter();
    // A locked worktree stays in Git's list without its folder.
    let there = known.filter(|worktree| Path::new(&worktree.path).exists());
    let places = there.map(|mut worktree| {
        worktree.path = real(&worktree.path);
        Place {
            created_at: created(&worktree.path),
            is_here: worktree.path == here,
            worktree,
        }
    });
    Ok(places.collect())
}

/// Whether a folder is in one of the worktrees that Paseo keeps in `all`.
fn is_within(folder: &str, all: &Path) -> bool {
    let all = real(&all.to_string_lossy());
    let real = real(folder);
    let below = Path::new(&real).strip_prefix(&all);
    below.is_ok_and(|below| below.components().count() > 1)
}

/// Whether Paseo takes a folder for its own by its place alone. It looks only at paths with this name in them, so
/// that a chosen folder with another name has only the worktrees with a note.
pub(super) fn is_placed(folder: &str, all: &Path) -> bool {
    folder.contains("/worktrees/") && is_within(folder, all)
}

/// Whether a folder is the one with all worktrees, or in it.
pub(super) fn is_below(folder: &str, all: &Path) -> bool {
    Path::new(&real(folder)).starts_with(real(&all.to_string_lossy()))
}

pub(super) fn real(path: &str) -> String {
    let real = std::fs::canonicalize(path);
    real.map_or_else(|_| path.into(), |path| path.to_string_lossy().into_owned())
}

fn created(path: &str) -> String {
    let created = std::fs::metadata(path).and_then(|found| {
        // Some systems do not know when a folder was made.
        found.created().or_else(|_| found.modified())
    });
    let created = created.ok().and_then(|time| Timestamp::try_from(time).ok());
    format!("{:.3}", created.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    #[tokio::test]
    async fn knows_which_folder_is_meant() {
        let base = TestFolder::new();
        std::fs::create_dir(base.0.join("repo")).unwrap();
        let path = |name: &str| base.0.join(name).to_str().unwrap().to_owned();
        assert!(worktrees(&path("repo")).await.is_err());
        let side = path("side");
        let add = format!("worktree add -q -b side {side}");
        let all = ["init -q -b main", "commit -q --allow-empty -m one", &add];
        commands(&path("repo"), &all).await;
        std::fs::create_dir(format!("{side}/deep")).unwrap();
        let found = worktrees(&format!("{side}/deep")).await.unwrap();
        let shown = found.iter().map(|place| {
            let worktree = &place.worktree;
            (worktree.branch.as_deref(), place.is_here)
        });
        assert_eq!(
            shown.collect::<Vec<_>>(),
            [(Some("main"), false), (Some("side"), true)]
        );
        assert!(found[0].created_at.starts_with("20"));
    }
}
