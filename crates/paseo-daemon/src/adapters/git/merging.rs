use std::path::Path;

use paseo_core::git::{Named, Update};

use super::branches::{NotDone, need_repository};
use super::command::{Call, Failure, run};
use super::commits::newest;
use super::diffs::{Unread, named_commit};
use super::{Places, branch, git, read_refs};

/// How the commits of a branch get into another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Merge {
    Whole,
    /// As one new commit.
    Squashed,
}

/// Merges the current branch into `base`, and returns the folder in which this happened. That is another one
/// if `base` is checked out there.
pub async fn merge_into(folder: &str, base: &str, how: Merge) -> Result<String, NotDone> {
    let missing = || NotDone::NoRepository(folder.to_owned());
    let places = Places::of(folder).await.ok_or_else(missing)?;
    let current = branch(folder, &places.own).await;
    let current = current.ok_or(NotDone::NoCurrentBranch("merge"))?;
    let refs = read_refs(folder).await?;
    let target = refs.target(base);
    let target = target.ok_or_else(|| NotDone::NoTarget(base.to_owned()))?;
    if target == current {
        return Err(NotDone::IntoItself);
    }
    let there = checked_out_in(folder, target).await;
    let place = there.unwrap_or_else(|| places.root.clone());
    let before = match Path::new(&place) == Path::new(&places.root) {
        true => Some(current.as_str()),
        false => None,
    };
    let merged = merge(&place, &current, target, how).await;
    let merged = match merged {
        Err(error) if stop_conflict(&place, &error).await => {
            Err(NotDone::ConflictInBase(current.clone(), target.to_owned()))
        }
        merged => merged.map_err(NotDone::from),
    };
    if let Some(before) = before {
        // The user stays on their branch, also if this did not work.
        let _ = change(&place, &["checkout", before]).await;
    }
    merged.map(|()| place)
}

async fn merge(place: &str, from: &str, into: &str, how: Merge) -> Result<(), Failure> {
    let source = format!("refs/heads/{from}");
    change(place, &["checkout", into]).await?;
    match how {
        Merge::Whole => change(place, &["merge", &source]).await,
        Merge::Squashed => {
            change(place, &["merge", "--squash", &source]).await?;
            let message = format!("Squash merge {from} into {into}");
            change(place, &["commit", "-m", &message]).await
        }
    }
}

/// Merges `base`, or else the main branch, into the current branch.
pub async fn merge_from(folder: &str, base: Option<&str>, only_clean: bool) -> Result<(), NotDone> {
    need_repository(folder).await?;
    let own = git(folder, &["rev-parse", "--absolute-git-dir"]).await;
    let current = branch(folder, &own.unwrap_or_default()).await;
    let current = current.ok_or(NotDone::NoCurrentBranch("merge"))?;
    let refs = read_refs(folder).await?;
    let from = match base {
        Some("") => None,
        base => refs.update_from(base),
    };
    let from = from.ok_or(NotDone::NoBase)?;
    if only_clean {
        let status = run(folder, &["status", "--porcelain"]).await?;
        if !status.text().trim().is_empty() {
            return Err(NotDone::Dirty);
        }
    }
    let from = match from {
        Update::Branch(branch) => newest(folder, branch).await?,
        Update::Missing(name) => return Err(Unread::NoBase(name).into()),
        Update::Commit(name) => {
            let reference = named_commit(folder, name).await?;
            Named {
                name: reference.clone(),
                reference,
            }
        }
    };
    if from.reference == format!("refs/heads/{current}") {
        return Ok(());
    }
    match change(folder, &["merge", &from.reference]).await {
        Err(error) if stop_conflict(folder, &error).await => {
            Err(NotDone::ConflictHere(from.name, current))
        }
        merged => Ok(merged?),
    }
}

/// Whether a merge failed because both sides changed the same lines. Then the merge is taken back.
async fn stop_conflict(folder: &str, error: &Failure) -> bool {
    let Some(open) = git(folder, &["ls-files", "-u"]).await else {
        return false;
    };
    // Git may already have settled the conflict as the user did last time, but still stops then.
    let printed = match error {
        Failure::Refused { printed, .. } => printed,
        _ => "",
    };
    let text = format!("{error}{printed}").to_lowercase();
    let says_so = text.contains("conflict") || text.contains("automatic merge failed");
    let is_conflict = !open.is_empty() || says_so;
    if is_conflict {
        let _ = change(folder, &["merge", "--abort"]).await;
    }
    is_conflict
}

pub(super) async fn change(folder: &str, args: &[&str]) -> Result<(), Failure> {
    Call::new(folder, args).changes().run().await.map(drop)
}

/// The folder in which a branch is checked out.
async fn checked_out_in(folder: &str, branch: &str) -> Option<String> {
    let branch = format!("refs/heads/{branch}");
    let format = "--format=%(refname)%00%(worktreepath)%00";
    let printed = git(folder, &["for-each-ref", format, &branch]).await?;
    let mut found = printed.split("\0\n").filter_map(|one| one.split_once('\0'));
    let (_, place) = found.find(|(name, _)| *name == branch)?;
    let place = place.trim_end_matches('\0');
    (!place.is_empty()).then(|| place.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    /// `side` is checked out and has a file of its own. `main` has another one.
    async fn repository() -> (TestFolder, String) {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap().to_owned();
        let write = |name: &str, text: &str| std::fs::write(folder.0.join(name), text).unwrap();
        write("a", "a");
        // The merges of the daemon are the user's own, so the repository has to know a name.
        let named = ["config user.name T", "config user.email t@example.com"];
        commands(&path, &["init -q -b main", named[0], named[1]]).await;
        commands(&path, &["add .", "commit -q -m a"]).await;
        commands(&path, &["switch -q -c side"]).await;
        write("s", "s");
        commands(&path, &["add .", "commit -q -m s", "switch -q main"]).await;
        write("m", "m");
        commands(&path, &["add .", "commit -q -m m", "switch -q side"]).await;
        (folder, path)
    }

    async fn subjects(path: &str, of: &str) -> usize {
        let log = git(path, &["log", "--format=%s", of]).await.unwrap();
        log.lines().count()
    }

    #[tokio::test]
    async fn a_branch_goes_into_its_base_and_stays_checked_out() {
        for (how, count) in [(Merge::Whole, 4), (Merge::Squashed, 3)] {
            let (_folder, path) = repository().await;
            merge_into(&path, "main", how).await.unwrap();
            assert_eq!(subjects(&path, "main").await, count);
            assert!(std::fs::exists(format!("{path}/s")).unwrap());
            assert!(!std::fs::exists(format!("{path}/m")).unwrap());
            let itself = merge_into(&path, "side", how).await;
            assert!(matches!(itself, Err(NotDone::IntoItself)));
        }
    }

    #[tokio::test]
    async fn a_base_that_is_open_elsewhere_is_changed_there() {
        let (folder, path) = repository().await;
        let other = folder.0.join(".git/other");
        let other = other.to_str().unwrap();
        commands(&path, &[&format!("worktree add -q {other} main")]).await;
        let place = merge_into(&path, "main", Merge::Whole).await.unwrap();
        assert!(Path::new(&place).ends_with(".git/other"));
        assert!(std::fs::exists(format!("{other}/s")).unwrap());
    }

    #[tokio::test]
    async fn a_conflict_leaves_everything_as_it_was() {
        let (folder, path) = repository().await;
        std::fs::write(folder.0.join("m"), "other").unwrap();
        commands(&path, &["add .", "commit -q -m other"]).await;
        let error = merge_into(&path, "main", Merge::Whole).await.unwrap_err();
        assert_eq!(
            error.to_string(),
            "Merge conflict while merging side into main"
        );
        let error = merge_from(&path, None, true).await.unwrap_err();
        assert_eq!(
            error.to_string(),
            "Merge conflict while merging refs/heads/main into side. Please merge manually."
        );
        assert_eq!(git(&path, &["status", "--porcelain"]).await.unwrap(), "");
    }

    #[tokio::test]
    async fn a_conflict_that_git_settles_by_itself_is_one_too() {
        let (folder, path) = repository().await;
        let write = |text: &str| std::fs::write(folder.0.join("m"), text).unwrap();
        write("other");
        let settings = [
            "config rerere.enabled true",
            "config rerere.autoupdate true",
        ];
        commands(&path, &settings).await;
        commands(&path, &["add .", "commit -q -m other"]).await;
        assert!(change(&path, &["merge", "main"]).await.is_err());
        write("both");
        commands(
            &path,
            &["add .", "commit -q -m both", "reset -q --hard HEAD~1"],
        )
        .await;
        let error = merge_from(&path, None, true).await.unwrap_err();
        assert!(matches!(error, NotDone::ConflictHere(..)), "{error}");
        assert!(!folder.0.join(".git/MERGE_HEAD").exists());
    }

    #[tokio::test]
    async fn the_base_comes_into_a_branch() {
        let (folder, path) = repository().await;
        std::fs::write(folder.0.join("a"), "b").unwrap();
        assert!(matches!(
            merge_from(&path, None, true).await,
            Err(NotDone::Dirty)
        ));
        merge_from(&path, None, false).await.unwrap();
        assert!(folder.0.join("m").exists());
        let error = merge_from(&path, Some("refs/heads/x"), false).await;
        let error = error.unwrap_err().to_string();
        assert_eq!(error, "Base ref not found: refs/heads/x");
    }
}
