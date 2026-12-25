use std::path::Path;

use paseo_core::git::{Config, Place, Push, Refusal, push};

use super::branches::{NotDone, need_repository};
use super::command::{Call, Failure, run};
use super::diffs::Unread;
use super::making::is_made;
use super::merging::change;
use super::report::goes_up;
use super::{branch, git, refs_of_checkout};

/// Gets the commits of the branch that the current one follows.
pub async fn pull(folder: &str) -> Result<(), NotDone> {
    let (own, _) = current(folder, "pull").await?;
    let Err(error) = change(folder, &["pull"]).await else {
        return Ok(());
    };
    let is_there = |name: &str| Path::new(&own).join(name).exists();
    if is_there("MERGE_HEAD") {
        let _ = change(folder, &["merge", "--abort"]).await;
    }
    if is_there("rebase-merge") || is_there("rebase-apply") {
        let _ = change(folder, &["rebase", "--abort"]).await;
    }
    Err(error.into())
}

/// Sends the current branch to its remote. `all` has the worktrees that Paseo made.
pub async fn send(folder: &str, all: &Path) -> Result<(), NotDone> {
    let (_, branch) = current(folder, "push").await?;
    let config = git(folder, &["config", "--list", "-z"]).await;
    let config = Config::read(&config.unwrap_or_default());
    let to = |place: &Place| format!("HEAD:refs/heads/{}", place.branch);
    match push(&config, &branch, is_made(folder, all)) {
        Push::Refused(reason) => Err(NotDone::NotSent(reason)),
        Push::Configured(place) => {
            change(folder, &["push", &place.remote, &to(&place)]).await?;
            Ok(remember(folder, &config, &branch, &place).await?)
        }
        Push::IfGitAgrees(place) if !goes_up(folder, &branch, &place.remote).await => {
            Err(NotDone::NotSent(Refusal::GitDisagrees {
                branch,
                follows: place,
            }))
        }
        Push::Upstream(place) | Push::IfGitAgrees(place) => {
            Ok(change(folder, &["push", "-u", &place.remote, &to(&place)]).await?)
        }
        Push::Publish => {
            let branch = format!("refs/heads/{branch}");
            Ok(change(folder, &["push", "-u", "origin", &branch]).await?)
        }
    }
}

/// A branch that is on `origin` now, so that there can be a pull request for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub branch: String,
    /// The branch that shall get its commits.
    pub base: String,
}

/// Sends the current branch to `origin`, whatever else is set up for it. Without `base`, the branch that Paseo wrote
/// down for this worktree shall get its commits, or else the main branch. `all` has the worktrees that Paseo made.
pub async fn send_for_request(
    folder: &str,
    base: Option<&str>,
    all: &Path,
) -> Result<Sent, NotDone> {
    need_repository(folder).await?;
    let own = git(folder, &["rev-parse", "--absolute-git-dir"]).await;
    let branch = branch(folder, &own.unwrap_or_default()).await;
    let refs = refs_of_checkout(folder, all).await?;
    let main = || refs.base(None).map(|base| base.branch);
    let base = refs.asked(base).map_err(Unread::from)?;
    let base = base.map(str::to_owned).or_else(main);
    let branch = branch.ok_or(NotDone::NoHead)?;
    let base = base.filter(|base| !base.is_empty());
    let base = base.ok_or(NotDone::NoRequestBase)?;
    let target = refs.request_target(&base);
    let target = target.ok_or_else(|| NotDone::NoRequestTarget(base.clone()))?;
    let here = format!("refs/heads/{branch}");
    change(folder, &["push", "-u", "origin", &here]).await?;
    Ok(Sent {
        base: target.to_owned(),
        branch,
    })
}

/// The Git folder and the branch of a checkout.
async fn current(folder: &str, purpose: &'static str) -> Result<(String, String), NotDone> {
    need_repository(folder).await?;
    let own = git(folder, &["rev-parse", "--absolute-git-dir"]).await;
    let own = own.unwrap_or_default();
    let branch = branch(folder, &own).await;
    let branch = branch.ok_or(NotDone::NoCurrentBranch(purpose))?;
    Ok((own, branch))
}

/// A push to a chosen place does not tell Git what the remote has now, so this does.
async fn remember(
    folder: &str,
    config: &Config,
    branch: &str,
    sent: &Place,
) -> Result<(), Failure> {
    let of_branch = |setting: &str| config.of_branch(branch, setting);
    let there = format!("refs/heads/{}", sent.branch);
    match (of_branch("remote"), of_branch("merge")) {
        (None, None) => {
            if mark(folder, sent, &sent.remote).await? {
                let setting = |name: &str| format!("branch.{branch}.{name}");
                change(folder, &["config", &setting("remote"), &sent.remote]).await?;
                change(folder, &["config", &setting("merge"), &there]).await?;
            }
        }
        (Some(followed), Some(merge)) if merge == there => {
            let address = async |remote: &str| {
                let address = git(folder, &["remote", "get-url", "--push", remote]).await;
                address.filter(|address| !address.is_empty())
            };
            let (own, other) = tokio::join!(address(followed), address(&sent.remote));
            if own.is_some() && own == other {
                mark(folder, sent, followed).await?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Notes that a branch of a remote is where this checkout is. `false` if its name is not possible.
async fn mark(folder: &str, sent: &Place, remote: &str) -> Result<bool, Failure> {
    let name = format!("refs/remotes/{remote}/{}", sent.branch);
    match run(folder, &["check-ref-format", &name]).await {
        Err(Failure::Refused { code, .. }) if code == "1" => return Ok(false),
        checked => checked?,
    };
    let update = Call::new(folder, &["update-ref", &name, "HEAD"]);
    update.changes().run().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    /// Two copies of a repository. Changes go from one to the other through `there`.
    async fn copies() -> (TestFolder, String, String) {
        let base = TestFolder::new();
        let path = |name: &str| base.0.join(name).to_str().unwrap().to_owned();
        let (there, one, two) = (path("there"), path("one"), path("two"));
        let outside = path("");
        let make = format!("init -q --bare -b main {there}");
        let copy = |to: &str| format!("clone -q {there} {to}");
        commands(&outside, &[&make, &copy(&one)]).await;
        let first = [
            "switch -q -c main",
            "commit -q --allow-empty -m a",
            "push -q -u origin main",
        ];
        commands(&one, &first).await;
        commands(&outside, &[&copy(&two)]).await;
        (base, one, two)
    }

    async fn head(folder: &str, of: &str) -> Option<String> {
        git(folder, &["rev-parse", "--verify", "--quiet", of]).await
    }

    #[tokio::test]
    async fn commits_go_to_the_remote_and_from_there_to_others() {
        let (_base, one, two) = copies().await;
        commands(&one, &["commit -q --allow-empty -m b"]).await;
        send(&one, Path::new("/none")).await.unwrap();
        pull(&two).await.unwrap();
        assert_eq!(head(&one, "HEAD").await, head(&two, "HEAD").await);
        commands(&one, &["switch -q -c new"]).await;
        send(&one, Path::new("/none")).await.unwrap();
        assert!(head(&one, "origin/new").await.is_some());
        commands(&one, &["checkout -q --detach"]).await;
        let error = send(&one, Path::new("/none"))
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(error, "Unable to determine current branch for push");
    }

    #[tokio::test]
    async fn a_pull_with_a_conflict_is_taken_back() {
        let (_base, one, two) = copies().await;
        for (folder, text) in [(&one, "one"), (&two, "two")] {
            std::fs::write(format!("{folder}/a"), text).unwrap();
            commands(folder, &["add .", "commit -q -m b"]).await;
        }
        send(&one, Path::new("/none")).await.unwrap();
        for rebase in ["false", "true"] {
            commands(&two, &[&format!("config pull.rebase {rebase}")]).await;
            assert!(pull(&two).await.is_err());
            assert_eq!(git(&two, &["status", "--porcelain"]).await.unwrap(), "");
        }
    }

    #[tokio::test]
    async fn after_a_push_to_a_chosen_place_the_branch_follows_it() {
        let (_base, one, _two) = copies().await;
        let chosen = [
            "switch -q -c mine",
            "commit -q --allow-empty -m b",
            "config branch.mine.pushRemote origin",
            "config remote.origin.push HEAD:refs/heads/theirs",
        ];
        commands(&one, &chosen).await;
        send(&one, Path::new("/none")).await.unwrap();
        assert_eq!(head(&one, "origin/theirs").await, head(&one, "HEAD").await);
        let follows = git(&one, &["config", "branch.mine.merge"]).await;
        assert_eq!(follows.as_deref(), Some("refs/heads/theirs"));
    }
}
