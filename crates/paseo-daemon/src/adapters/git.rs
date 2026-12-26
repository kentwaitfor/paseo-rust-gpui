//! Reads repositories with the `git` command.

use std::path::{Path, PathBuf};

use paseo_core::git::Refs;
use paseo_core::workspaces::{Checkout, Ours};

mod arrivals;
mod branches;
mod cloning;
mod command;
mod commits;
mod committed;
mod committing;
pub mod diffs;
mod discarding;
mod fetching;
mod files;
mod lines;
mod looks;
mod making;
mod merging;
mod notes;
mod places;
mod removing;
mod report;
mod sending;
mod shared;
mod turns;
mod watching;
mod worktrees;

pub use arrivals::{Arrivals, Mark};
pub use branches::{
    Found, NotDone, Source, Unnamed, find, need_repository, rename, save, stashes, suggest, switch,
    take_back,
};
pub use cloning::{NotCloned, clone};
pub use command::Failure;
use command::run;
pub use commits::commits;
pub use committed::committed;
pub use committing::commit;
pub use discarding::discard;
pub use fetching::fetch;
pub use files::rename_file;
pub use lines::changed_lines;
pub use making::{
    Again, Made, NotMade, Tip, is_made, made_worktrees, main_checkout, make, make_again, remotes,
    set_base, undo,
};
pub use merging::{Merge, merge_from, merge_into};
pub use notes::{UnreadNote, change as change_note, noted};
use places::Places;
pub use removing::{Loss, NotRemoved, branch_or_folder, head, loss, note_of, remove, shown_branch};
pub use report::{Report, Unreadable, report};
pub use sending::{pull, send, send_for_request};
pub use turns::{limit, with_urgency};
pub use watching::{NotWatched, Told, Watched, watch};
pub use worktrees::{Place, worktrees};

/// Runs a command that only reads. `None` if it fails.
async fn git(folder: &str, args: &[&str]) -> Option<String> {
    let printed = run(folder, args).await.ok()?;
    Some(printed.text().trim_end().to_owned())
}

/// The branches that a repository knows.
async fn read_refs(folder: &str) -> Result<Refs, Failure> {
    let remotes = run(folder, &["remote"]);
    let (refs, remotes) = tokio::try_join!(print_refs(folder), remotes)?;
    Ok(Refs::read(&refs, &remotes.text()))
}

async fn print_refs(folder: &str) -> Result<String, Failure> {
    let format = format!("--format={}", Refs::FORMAT);
    let refs = ["for-each-ref", &format, "refs/heads/", "refs/remotes/"];
    Ok(run(folder, &refs).await?.text())
}

/// The same for a checkout, which can have a base of its own.
async fn refs_of_checkout(folder: &str, all: &Path) -> Result<Refs, Failure> {
    let kept = notes::kept_base(folder, all)?;
    Ok(read_refs(folder).await?.with_kept(kept))
}

/// The branch of a checkout, whose Git folder is `own`. Without a commit there is none.
async fn branch(folder: &str, own: &str) -> Option<String> {
    let head = git(folder, &["rev-parse", "--symbolic-full-name", "HEAD"]).await?;
    branch_of(&head, own)
}

/// The same from the full name of what is checked out.
fn branch_of(head: &str, own: &str) -> Option<String> {
    match head.strip_prefix("refs/heads/") {
        Some(name) => Some(name.to_owned()),
        None => report::moving(own),
    }
}

/// The Git folder that all worktrees of a repository share.
pub async fn shared_folder(folder: &str) -> Option<PathBuf> {
    let common = PathBuf::from(Places::of(folder).await?.common);
    Some(std::fs::canonicalize(&common).unwrap_or(common))
}

/// What a folder is. `all` has the worktrees that Paseo made.
pub async fn checkout(folder: &str, all: &Path) -> Result<Checkout, UnreadNote> {
    let Some((places, head)) = Places::with_head(folder).await else {
        return Ok(Checkout::None);
    };
    let branch = head.and_then(|head| branch_of(&head, &places.own));
    let (remote, main_root) = tokio::join!(
        git(folder, &["config", "--get", "remote.origin.url"]),
        places.main_root(folder),
    );
    let ours = match making::is_made(folder, all) {
        true => ours(folder, all, branch.as_deref()).await?,
        false => None,
    };
    Ok(Checkout::Git {
        root: places.root,
        branch,
        remote,
        main_root,
        ours,
    })
}

/// Without anything to compare it with, Paseo treats its worktree like any other.
async fn ours(folder: &str, all: &Path, branch: Option<&str>) -> Result<Option<Ours>, UnreadNote> {
    let note = notes::kept(folder, all)?;
    let untrusted = note
        .as_ref()
        .and_then(|note| note.untrusted_source().cloned());
    let base = note.map(|note| note.base().to_owned());
    let has_base = match &base {
        Some(_) => true,
        None => {
            let refs = read_refs(folder).await;
            refs.is_ok_and(|refs| refs.base(branch).is_some())
        }
    };
    Ok(has_base.then_some(Ours { base, untrusted }))
}

/// Files and folders that Git leaves out, from this folder.
pub async fn ignored(folder: &str) -> Vec<String> {
    let args = [
        "ls-files",
        "-o",
        "-i",
        "--directory",
        "--exclude-standard",
        "-z",
    ];
    let paths = git(folder, &args).await.unwrap_or_default();
    let paths = paths.split('\0').filter(|path| !path.is_empty());
    paths.map(str::to_owned).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Paseo made no worktrees.
    pub fn none() -> &'static Path {
        Path::new("/none")
    }

    /// Runs commands that change a repository. Their words are divided by single spaces.
    pub async fn commands(folder: &str, commands: &[&str]) {
        for command in commands {
            let person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
            let args: Vec<&str> = person.into_iter().chain(command.split(' ')).collect();
            assert!(git(folder, &args).await.is_some(), "git {command}");
        }
    }

    #[tokio::test]
    async fn finds_the_first_folder_of_a_worktree() {
        let base = std::env::temp_dir().join(format!("paseo-git-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("repo")).unwrap();
        let base = base.canonicalize().unwrap();
        let path = |name: &str| base.join(name).to_str().unwrap().to_owned();
        assert_eq!(
            checkout(&path("repo"), none()).await.unwrap(),
            Checkout::None
        );
        let person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
        let commit = [
            &person[..],
            &["commit", "-q", "--allow-empty", "-m", "first"],
        ]
        .concat();
        let worktree = path("extra");
        for args in [
            &["init", "-q", "-b", "main"][..],
            &commit,
            &["worktree", "add", "-q", "-b", "side", &worktree],
        ] {
            git(&path("repo"), args).await.unwrap();
        }
        let expected = |root: &str, branch: &str, main_root| Checkout::Git {
            root: path(root),
            branch: Some(branch.into()),
            remote: None,
            main_root,
            ours: None,
        };
        assert_eq!(
            checkout(&path("repo"), none()).await.unwrap(),
            expected("repo", "main", None)
        );
        assert_eq!(
            checkout(&worktree, none()).await.unwrap(),
            expected("extra", "side", Some(path("repo")))
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[tokio::test]
    async fn a_branch_needs_a_commit_and_stays_during_a_rebase() {
        let folder = crate::adapters::files::TestFolder::new();
        let path = folder.0.to_str().unwrap();
        let branch = || async {
            match checkout(path, none()).await.unwrap() {
                Checkout::Git { branch, .. } => branch,
                Checkout::None => panic!("no repository"),
            }
        };
        commands(path, &["init -q -b main"]).await;
        assert_eq!(branch().await, None);
        commands(path, &["commit -q --allow-empty -m one"]).await;
        assert_eq!(branch().await.as_deref(), Some("main"));
        // Now `main` alone could also mean the tag.
        commands(path, &["tag main"]).await;
        assert_eq!(branch().await.as_deref(), Some("main"));
        commands(path, &["checkout -q --detach"]).await;
        assert_eq!(branch().await, None);
        let rebase = folder.0.join(".git/rebase-merge");
        std::fs::create_dir(&rebase).unwrap();
        std::fs::write(rebase.join("head-name"), "refs/heads/side\n").unwrap();
        assert_eq!(branch().await.as_deref(), Some("side"));
    }
}
