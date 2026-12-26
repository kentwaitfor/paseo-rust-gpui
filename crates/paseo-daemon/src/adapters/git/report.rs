use std::path::Path;

use paseo_core::git::{
    BaseBranch, Config, Distance, From, Head, Lines, NOTE, Push, Refs, Status, Upstream, head,
    is_apart, pull_remote, push,
};
use paseo_core::pull_requests::Search;
use serde_json::Value;

use super::diffs::named_commit;
use super::making::is_made;
use super::notes::{UnreadNote, kept_base};
use super::{Places, git, print_refs};

/// The state of a checkout, read once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub root: String,
    /// The repository's first folder, if this one is an extra worktree of it.
    pub main_root: Option<String>,
    /// The path from the root to the folder that was asked for. Empty for the root itself.
    pub below_root: Option<String>,
    pub branch: Option<String>,
    pub dirty: bool,
    /// The address of `origin`.
    pub remote: Option<String>,
    pub base: Option<Base>,
    /// The repository's main branch.
    pub main: Option<String>,
    /// Paseo made this worktree.
    pub is_ours: bool,
    /// How far the branch is from its base. `None` on the base branch.
    pub apart: Option<Distance>,
    pub upstream: Upstream,
    pub pull_remote: Option<String>,
    pub push_remote: Option<String>,
    /// How a code host knows the pull request of this branch.
    pub search: Option<Search>,
    pub is_made_by_paseo: bool,
    /// What the changed lines are counted from. `None` if there is nothing.
    pub lines_from: Option<String>,
}

/// What a checkout is compared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base {
    /// The full name if Paseo wrote one down, and otherwise that of the main branch.
    pub name: String,
    pub branch: Option<BaseBranch>,
    /// The full name of what is there. `None` if it is gone.
    pub reference: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum Unreadable {
    #[error("Git could not read the repository at {0}")]
    Git(String),
    #[error(transparent)]
    Note(UnreadNote),
}

/// Reads a checkout. `None` if the folder is not in a repository. `all` has the worktrees that Paseo made.
pub async fn report(folder: &str, all: &Path) -> Result<Option<Report>, Unreadable> {
    let Some(places) = Places::known(folder).await else {
        return Ok(None);
    };
    let unreadable = || Unreadable::Git(folder.to_owned());
    let status = [
        "status",
        "--porcelain=v2",
        "--branch",
        "--ahead-behind",
        "--untracked-files=normal",
    ];
    let (status, config, refs, main_root) = tokio::join!(
        git(folder, &status),
        git(folder, &["config", "--list", "-z"]),
        print_refs(folder),
        places.main_root(folder),
    );
    let status = status.as_deref().and_then(Status::read);
    let status = status.ok_or_else(unreadable)?;
    let config = Config::read(&config.unwrap_or_default());
    let kept = kept_base(folder, all).map_err(Unreadable::Note)?;
    let refs = refs.map_err(|_| unreadable())?;
    let remotes = match has_old_remotes(Path::new(&places.common)) {
        true => git(folder, &["remote"]).await.ok_or_else(unreadable)?,
        false => config.remotes().join("\n"),
    };
    let refs = Refs::read(&refs, &remotes).with_kept(kept);

    let branch = match &status.commit {
        Some(_) => status.branch.clone().or_else(|| moving(&places.own)),
        None => None,
    };
    let is_ours = is_made(folder, all);
    let base = match refs.basis(branch.as_deref()) {
        Some(basis) => Some(Base {
            reference: match basis.from {
                From::Branch(name) => Some(name),
                From::Commit(name) => named_commit(folder, name).await.ok(),
                From::Missing(_) => None,
            },
            name: basis.name,
            branch: basis.branch,
        }),
        None => None,
    };
    let apart = async {
        let (Some(base), Some(branch)) = (&base, &branch) else {
            return Ok(None);
        };
        let Some(reference) = &base.reference else {
            return Ok(None);
        };
        if !is_apart(&base.name, branch) {
            return Ok(None);
        }
        let between = format!("{reference}...refs/heads/{branch}");
        let counts = git(folder, &["rev-list", "--left-right", "--count", &between]).await;
        Ok(distance(&counts.ok_or_else(unreadable)?))
    };
    let push_remote = async {
        let to = push(&config, branch.as_deref()?, is_ours);
        let agrees = match &to {
            Push::IfGitAgrees(place) => goes_up(folder, branch.as_deref()?, &place.remote).await,
            _ => false,
        };
        to.remote(agrees)
    };
    let (apart, push_remote) = tokio::join!(apart, push_remote);
    let of_branch = branch.as_deref();
    let lines_from = of_branch.and_then(|branch| {
        let base = base.as_ref();
        let base = base.map(|base| (base.name.as_str(), base.reference.as_deref()));
        let from = Lines::compared_with(branch, base)?;
        (!is_branch(&from) || refs.has(&from)).then_some(from)
    });
    let note = note(&places.own);
    let search = of_branch.map(|local| {
        let base = base.as_ref().map(|base| base.name.as_str());
        let Head { branch, owner } = head(&config, local, base, note.as_ref());
        Search {
            branch,
            owner,
            commit: status.commit.clone(),
            local: local.to_owned(),
        }
    });
    Ok(Some(Report {
        below_root: below(&places.root, folder),
        dirty: status.dirty,
        remote: config.of_remote("origin", "url").map(str::to_owned),
        apart: apart?,
        upstream: of_branch.map_or(Upstream::None, |branch| {
            status.upstream(branch, &config, &refs.tracking(branch))
        }),
        pull_remote: of_branch
            .and_then(|branch| pull_remote(&config, branch))
            .map(str::to_owned),
        push_remote,
        search,
        is_made_by_paseo: note.is_some(),
        lines_from,
        root: places.root,
        main_root,
        main: refs.base(of_branch).map(|main| main.reference),
        // Without anything to compare it with, Paseo treats it like any other.
        is_ours: is_ours && base.is_some(),
        branch,
        base,
    }))
}

fn is_branch(reference: &str) -> bool {
    let kinds = ["refs/heads/", "refs/remotes/"];
    kinds.iter().any(|kind| reference.starts_with(kind))
}

/// Whether there can be remotes that are not in the settings, as very old versions of Git wrote them.
fn has_old_remotes(common: &Path) -> bool {
    let has_files = |name: &str| {
        let files = std::fs::read_dir(common.join(name)).ok();
        let mut files = files.into_iter().flatten().flatten();
        files.any(|file| !file.file_name().as_encoded_bytes().starts_with(b"."))
    };
    // With this variable, Git prints other settings than it uses.
    std::env::var_os("GIT_CONFIG").is_some() || ["remotes", "branches"].into_iter().any(has_files)
}

/// What Paseo wrote down about a worktree whose Git folder is `own`.
fn note(own: &str) -> Option<Value> {
    let text = std::fs::read(Path::new(own).join(NOTE)).ok()?;
    serde_json::from_slice(&text).ok()
}

/// The branch whose commits Git is moving in a rebase.
pub(super) fn moving(own: &str) -> Option<String> {
    ["rebase-merge", "rebase-apply"].iter().find_map(|step| {
        let name = std::fs::read_to_string(Path::new(own).join(step).join("head-name")).ok()?;
        let name = name.trim();
        let name = name.strip_prefix("refs/heads/").unwrap_or(name);
        (!name.is_empty()).then(|| name.to_owned())
    })
}

/// Two counts with a tab in between: commits that only the base has, and those that only the branch has.
pub(super) fn distance(counts: &str) -> Option<Distance> {
    let (behind, ahead) = counts.trim().split_once('\t')?;
    Some(Distance {
        ahead: ahead.parse().ok()?,
        behind: behind.parse().ok()?,
    })
}

/// Whether a plain `git push` sends the branch to the one it follows. The remote counts too,
/// because two remotes can have the same branches.
pub(super) async fn goes_up(folder: &str, branch: &str, remote: &str) -> bool {
    let format = "--format=%(push:remotename)%00%(push)%00%(upstream)";
    let branch = format!("refs/heads/{branch}");
    let printed = git(folder, &["for-each-ref", format, &branch]).await;
    let printed = printed.unwrap_or_default();
    let parts: Vec<&str> = printed.trim().split('\0').collect();
    matches!(parts[..], [to, push, upstream] if to == remote && !push.is_empty() && push == upstream)
}

fn below(root: &str, folder: &str) -> Option<String> {
    let real = |path: &str| std::fs::canonicalize(path).unwrap_or_else(|_| path.into());
    let below = real(folder);
    let below = below.strip_prefix(real(root)).ok()?;
    Some(below.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands as run;

    /// A repository with a branch `side`, one commit after `main`, on a remote.
    async fn repository(base: &TestFolder) -> String {
        let path = |name: &str| base.0.join(name).to_str().unwrap().to_owned();
        std::fs::create_dir_all(base.0.join("repo/deep")).unwrap();
        let commands = [
            "init -q -b main",
            "commit -q --allow-empty -m one",
            &format!("init -q --bare {}", path("there")),
            &format!("remote add origin {}", path("there")),
            "push -q -u origin main",
            "switch -q -c side",
            "commit -q --allow-empty -m two",
        ];
        run(&path("repo"), &commands).await;
        path("repo")
    }

    #[tokio::test]
    async fn reads_a_branch_and_how_far_it_is() {
        let base = TestFolder::new();
        let repo = repository(&base).await;
        std::fs::write(format!("{repo}/new.txt"), "").unwrap();
        let found = report(&format!("{repo}/deep"), Path::new("/none"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found.below_root.as_deref(), Some("deep"));
        assert_eq!(found.branch.as_deref(), Some("side"));
        assert!(found.dirty);
        assert_eq!(
            found.base.unwrap().reference.unwrap(),
            "refs/remotes/origin/main"
        );
        let one = |ahead, behind| Some(Distance { ahead, behind });
        assert_eq!(found.apart, one(1, 0));
        assert_eq!(found.upstream, Upstream::None);
        assert_eq!(found.pull_remote, None);
        assert_eq!(found.push_remote.as_deref(), Some("origin"));

        run(
            &repo,
            &["switch -q main", "commit -q --allow-empty -m three"],
        )
        .await;
        let found = report(&repo, Path::new("/none")).await.unwrap().unwrap();
        assert_eq!(found.apart, None);
        assert_eq!(found.pull_remote.as_deref(), Some("origin"));
        assert_eq!(
            found.upstream,
            Upstream::Tracked {
                reference: "refs/remotes/origin/main".into(),
                distance: Distance {
                    ahead: 1,
                    behind: 0
                },
            }
        );
    }

    #[tokio::test]
    async fn only_pushes_past_origin_where_git_would() {
        let base = TestFolder::new();
        let repo = repository(&base).await;
        run(&repo, &["remote rename origin other", "switch -q main"]).await;
        let to = async || {
            report(&repo, Path::new("/none"))
                .await
                .unwrap()
                .unwrap()
                .push_remote
        };
        assert_eq!(to().await.as_deref(), Some("other"));
        run(&repo, &["config remote.pushDefault nowhere"]).await;
        assert_eq!(to().await, None);
    }

    #[tokio::test]
    async fn a_new_repository_and_a_plain_folder_have_little_to_say() {
        let base = TestFolder::new();
        let path = base.0.to_str().unwrap();
        assert_eq!(report(path, Path::new("/none")).await.unwrap(), None);
        run(path, &["init -q -b main"]).await;
        let found = report(path, Path::new("/none")).await.unwrap().unwrap();
        assert_eq!((found.branch, found.base), (None, None));
        assert_eq!(found.below_root.as_deref(), Some(""));
    }
}
