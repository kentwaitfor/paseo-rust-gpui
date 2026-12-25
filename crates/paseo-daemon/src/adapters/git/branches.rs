//! The branches and the stashes of a repository.

use std::path::Path;

use futures_util::future::join_all;
use paseo_core::git::{NewName, Refusal, Search, Stash, Suggestion, plain_name};

use super::command::{Call, Failure, run};
use super::diffs::Unread;
use super::notes::UnreadNote;
use super::report::{distance, report};
use super::{Places, branch, git, notes};

/// Why something was not done. The texts are Paseo's, because clients show them.
#[derive(Debug, thiserror::Error)]
pub enum NotDone {
    #[error("Not a git repository: {0}")]
    NoRepository(String),
    #[error("Invalid branch: {0}")]
    BadName(String),
    #[error("Branch not found: {0}")]
    NoBranch(String),
    #[error("Cannot rename branch in detached HEAD state")]
    OnNoBranch,
    #[error(
        "Working directory has uncommitted changes. Commit or stash before switching branches."
    )]
    NotSaved,
    #[error("Unable to inspect git status for {folder}: {reason}")]
    Unreadable { folder: String, reason: String },
    /// What was to be done is named here.
    #[error("Unable to determine current branch for {0}")]
    NoCurrentBranch(&'static str),
    #[error("Working directory has uncommitted changes.")]
    Dirty,
    #[error("Unable to determine base branch for merge")]
    NoBase,
    #[error("No local merge target is recorded for base ref {0}")]
    NoTarget(String),
    #[error("Unable to determine base branch for PR")]
    NoRequestBase,
    #[error("No target branch is recorded for base ref {0}")]
    NoRequestTarget(String),
    #[error("Unable to determine head branch for PR")]
    NoHead,
    #[error("Cannot merge a branch into itself")]
    IntoItself,
    #[error("Merge conflict while merging {0} into {1}")]
    ConflictInBase(String, String),
    #[error("Merge conflict while merging {0} into {1}. Please merge manually.")]
    ConflictHere(String, String),
    #[error("{0}")]
    NotSent(Refusal),
    #[error(transparent)]
    NotCompared(#[from] Unread),
    #[error(transparent)]
    Git(#[from] Failure),
}

/// Where a branch is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Here(String),
    /// Only on `origin`.
    OnOrigin(String),
}

/// Where a branch came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Local,
    Remote,
}

/// Looks for a branch by its name. `None` if there is none.
pub async fn find(folder: &str, name: &str) -> Result<Option<Found>, NotDone> {
    check_name(folder, name).await?;
    need_repository(folder).await?;
    let Some(plain) = plain_name(name) else {
        return Ok(None);
    };
    if plain != name {
        check_name(folder, plain).await?;
    }
    let is_there = async |name: String| {
        let find = Call::new(folder, &["rev-parse", "--verify", "--quiet", &name]);
        let found = find.also_fine(1).run().await?;
        Ok::<_, Failure>(!found.bytes.is_empty())
    };
    if is_there(format!("refs/heads/{plain}")).await? {
        return Ok(Some(Found::Here(plain.to_owned())));
    }
    let is_on_origin = is_there(format!("refs/remotes/origin/{plain}")).await?;
    Ok(is_on_origin.then(|| Found::OnOrigin(plain.to_owned())))
}

/// Git also takes names such as `@{-1}`, which stand for another branch.
pub(super) async fn check_name(folder: &str, name: &str) -> Result<(), NotDone> {
    let bad = || NotDone::BadName(name.to_owned());
    if name == "@" || name.contains("@{") || name.contains('\0') {
        return Err(bad());
    }
    match run(folder, &["check-ref-format", "--branch", name]).await {
        Err(Failure::Refused { code, .. }) if code == "1" || code == "128" => Err(bad()),
        checked => Ok(checked.map(drop)?),
    }
}

pub async fn need_repository(folder: &str) -> Result<(), NotDone> {
    let there = git(folder, &["rev-parse", "--git-dir"]).await;
    let missing = || NotDone::NoRepository(folder.to_owned());
    there.map(drop).ok_or_else(missing)
}

/// The branches that fit, and for those that are here and on `origin` how far they are apart.
pub async fn suggest(
    folder: &str,
    search: Search<'_>,
    by_whole_name: bool,
) -> Result<Vec<(Suggestion, Option<(i64, i64)>)>, NotDone> {
    need_repository(folder).await?;
    let format = format!("--format={}", Suggestion::FORMAT);
    let sort = "--sort=-committerdate";
    let list = ["for-each-ref", sort, &format, "refs/heads", "refs/remotes"];
    let printed = run(folder, &list).await?.text();
    if by_whole_name {
        let found = Suggestion::find_whole(&printed, search).into_iter();
        return Ok(found.map(|branch| (branch, None)).collect());
    }
    let found = Suggestion::find(&printed, search).into_iter();
    let found = found.map(async |branch| {
        let apart = apart(folder, &branch).await;
        (branch, apart)
    });
    Ok(join_all(found).await)
}

/// How many commits the branch here has more than the one on `origin`, and how many less.
async fn apart(folder: &str, branch: &Suggestion) -> Option<(i64, i64)> {
    let (local, remote) = (branch.local.as_ref()?, branch.remote.as_ref()?);
    if local == remote {
        return Some((0, 0));
    }
    let name = &branch.name;
    let between = format!("refs/remotes/origin/{name}...refs/heads/{name}");
    let counts = git(folder, &["rev-list", "--left-right", "--count", &between]).await?;
    let apart = distance(&counts)?;
    Some((apart.ahead.into(), apart.behind.into()))
}

/// Goes to a branch, and says where it was. There must be no unsaved changes. `all` has the worktrees
/// that Paseo made.
pub async fn switch(folder: &str, name: &str, all: &Path) -> Result<Source, NotDone> {
    let found = find(folder, name).await?;
    let found = found.ok_or_else(|| NotDone::NoBranch(name.to_owned()))?;
    let state = report(folder, all)
        .await
        .map_err(|error| NotDone::Unreadable {
            folder: folder.to_owned(),
            reason: error.to_string(),
        })?;
    let state = state.ok_or_else(|| NotDone::NoRepository(folder.to_owned()))?;
    if state.dirty {
        return Err(NotDone::NotSaved);
    }
    match found {
        Found::Here(name) => {
            let now = run(folder, &["rev-parse", "--abbrev-ref", "HEAD"]).await?;
            if now.text().trim() != name {
                let switch = Call::new(folder, &["checkout", &name]);
                switch.changes().run().await?;
            }
            Ok(Source::Local)
        }
        Found::OnOrigin(name) => {
            let from = format!("origin/{name}");
            let make = Call::new(folder, &["checkout", "-b", &name, "--track", &from]);
            make.changes().run().await?;
            Ok(Source::Remote)
        }
    }
}

/// Gives the current branch another name, and returns its name now.
pub async fn rename(folder: &str, name: &NewName) -> Result<Option<String>, NotDone> {
    let missing = || NotDone::NoRepository(folder.to_owned());
    let places = Places::of(folder).await.ok_or_else(missing)?;
    let before = branch(folder, &places.own).await;
    let before = before.ok_or(NotDone::OnNoBranch)?;
    let rename = Call::new(folder, &["branch", "-m", name.as_str()]);
    rename.changes().run().await?;
    let now = branch(folder, &places.own).await;
    if let Some(now) = &now {
        notes::rename(folder, &before, now).map_err(Failure::from)?;
    }
    Ok(now)
}

/// A branch whose name nobody chose.
pub struct Unnamed {
    folder: String,
    placeholder: String,
}

impl Unnamed {
    /// Finds one in the worktree around a folder. The note about the worktree then says that somebody looked,
    /// so a branch is found only once.
    pub async fn take(folder: &str, at: &str) -> Result<Option<Self>, UnreadNote> {
        // Paseo names nothing either if it cannot read the note.
        let Ok(Some(noted)) = notes::noted(folder) else {
            return Ok(None);
        };
        let Some(placeholder) = noted.note.placeholder() else {
            return Ok(None);
        };
        notes::change(folder, |note| note.attempted(at))?;
        let unnamed = Self {
            folder: folder.to_owned(),
            placeholder: placeholder.to_owned(),
        };
        Ok(unnamed.is_there().await.then_some(unnamed))
    }

    /// Whether the branch still has its old name.
    async fn is_there(&self) -> bool {
        let Some(places) = Places::of(&self.folder).await else {
            return false;
        };
        branch(&self.folder, &places.own).await.as_deref() == Some(&self.placeholder)
    }

    /// Gives the branch this name, or a similar one if there is such a branch. Returns the new name, or `None`
    /// if the branch keeps its old one.
    pub async fn name(self, wanted: &str) -> Result<Option<String>, NotDone> {
        let Ok(wanted) = NewName::new(wanted) else {
            return Ok(None);
        };
        if wanted.as_str() == self.placeholder || !self.is_there().await {
            return Ok(None);
        }
        for name in wanted.and_similar(&self.placeholder) {
            let full = format!("refs/heads/{}", name.as_str());
            let show = ["show-ref", "--verify", "--quiet", &full];
            if git(&self.folder, &show).await.is_none() {
                let now = rename(&self.folder, &name).await?;
                return Ok(Some(now.unwrap_or(name.as_str().to_owned())));
            }
        }
        Ok(None)
    }
}

pub async fn stashes(folder: &str) -> Result<Vec<Stash>, NotDone> {
    let printed = run(folder, &["stash", "list", Stash::FORMAT]).await?;
    Ok(Stash::read(&printed.text()))
}

/// Puts all changes aside, new files too.
pub async fn save(folder: &str, message: &str) -> Result<(), NotDone> {
    let save = ["stash", "push", "--include-untracked", "-m", message];
    Call::new(folder, &save).changes().run().await?;
    Ok(())
}

/// Brings the changes of a stash back.
pub async fn take_back(folder: &str, index: i64) -> Result<(), NotDone> {
    let stash = format!("stash@{{{index}}}");
    let take = Call::new(folder, &["stash", "pop", &stash]);
    take.changes().run().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    /// Has `main`, and `side` only on `origin`.
    async fn repository() -> (TestFolder, String) {
        let base = TestFolder::new();
        let path = |name: &str| base.0.join(name).to_str().unwrap().to_owned();
        std::fs::create_dir(base.0.join("there")).unwrap();
        std::fs::write(base.0.join("there/a"), "a").unwrap();
        let there = path("there");
        let first = ["init -q -b main", "add .", "commit -q -m a", "branch side"];
        commands(&there, &first).await;
        let clone = format!("clone -q {there} {}", path("here"));
        commands(&there, &[&clone]).await;
        let here = path("here");
        (base, here)
    }

    #[tokio::test]
    async fn a_branch_of_origin_is_made_here() {
        let (_base, here) = repository().await;
        let side = Some(Found::OnOrigin("side".into()));
        assert_eq!(find(&here, "origin/side").await.unwrap(), side);
        assert_eq!(
            switch(&here, "side", Path::new("/none")).await.unwrap(),
            Source::Remote
        );
        let side = Some(Found::Here("side".into()));
        assert_eq!(find(&here, "side").await.unwrap(), side);
        assert_eq!(
            switch(&here, "main", Path::new("/none")).await.unwrap(),
            Source::Local
        );
        let error = async |name| {
            switch(&here, name, Path::new("/none"))
                .await
                .unwrap_err()
                .to_string()
        };
        assert_eq!(error("gone").await, "Branch not found: gone");
        for name in ["@{-1}", "@", "a b", "-b"] {
            assert_eq!(error(name).await, format!("Invalid branch: {name}"));
        }
        std::fs::write(format!("{here}/a"), "b").unwrap();
        assert!(matches!(
            switch(&here, "side", Path::new("/none")).await,
            Err(NotDone::NotSaved)
        ));
    }

    #[tokio::test]
    async fn a_branch_that_went_on_is_apart_from_origin() {
        let (_base, here) = repository().await;
        commands(&here, &["commit -q --allow-empty -m b"]).await;
        let search = Search {
            text: "",
            limit: None,
        };
        let found = suggest(&here, search, false).await.unwrap();
        let mut found = found.iter().map(|(branch, apart)| (&*branch.name, *apart));
        assert_eq!(found.next(), Some(("main", Some((1, 0)))));
        assert_eq!(found.next(), Some(("side", None)));
        let whole = suggest(&here, search, true).await.unwrap();
        assert_eq!(whole.len(), 3);
    }

    #[tokio::test]
    async fn a_branch_gets_another_name() {
        let (base, here) = repository().await;
        let name = NewName::new("fix/a").unwrap();
        let renamed = rename(&here, &name).await.unwrap();
        assert_eq!(renamed.as_deref(), Some("fix/a"));
        commands(&here, &["checkout -q --detach"]).await;
        assert!(matches!(
            rename(&here, &name).await,
            Err(NotDone::OnNoBranch)
        ));
        let outside = base.0.to_str().unwrap();
        assert!(matches!(
            rename(outside, &name).await,
            Err(NotDone::NoRepository(_))
        ));
    }

    #[tokio::test]
    async fn changes_go_aside_and_come_back() {
        let (_base, here) = repository().await;
        std::fs::write(format!("{here}/new"), "b").unwrap();
        save(&here, &Stash::message(Some("main"))).await.unwrap();
        assert!(!std::fs::exists(format!("{here}/new")).unwrap());
        assert_eq!(stashes(&here).await.unwrap().len(), 1);
        take_back(&here, 0).await.unwrap();
        assert!(std::fs::exists(format!("{here}/new")).unwrap());
        assert!(take_back(&here, 0).await.is_err());
    }
}
