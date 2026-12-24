//! Reads repositories with the `git` command.

use std::path::Path;
use std::time::Duration;

use paseo_core::workspaces::Checkout;
use tokio::process::Command;

const LIMIT: Duration = Duration::from_secs(30);

/// Runs a command that only reads. `None` if it fails.
async fn git(folder: &str, args: &[&str]) -> Option<String> {
    let run = Command::new("git")
        .args(["-C", folder])
        .args(args)
        // Without this, reading can take a lock that the user's own Git command needs.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(LIMIT, run).await.ok()?.ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned()
    })
}

pub async fn checkout(folder: &str) -> Checkout {
    let places = [
        "rev-parse",
        "--path-format=absolute",
        "--show-toplevel",
        "--git-dir",
        "--git-common-dir",
    ];
    let Some(places) = git(folder, &places).await else {
        return Checkout::None;
    };
    let mut places = places.lines();
    let (Some(root), Some(own), Some(common)) = (places.next(), places.next(), places.next())
    else {
        return Checkout::None;
    };
    let main_root = async {
        if own == common {
            return None;
        }
        // Usually the shared folder is `.git` in the first worktree. Git knows the other cases.
        if Path::new(common)
            .file_name()
            .is_some_and(|name| name == ".git")
        {
            return Path::new(common).parent()?.to_str().map(str::to_owned);
        }
        let list = git(folder, &["worktree", "list", "--porcelain"]).await?;
        list.lines()
            .next()?
            .strip_prefix("worktree ")
            .map(str::to_owned)
    };
    let (branch, remote, main_root) = tokio::join!(
        git(folder, &["symbolic-ref", "--quiet", "--short", "HEAD"]),
        git(folder, &["config", "--get", "remote.origin.url"]),
        main_root,
    );
    Checkout::Git {
        root: root.into(),
        branch,
        remote,
        main_root,
    }
}

/// What has changed in a repository since the last commit and the last push.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub branch: Option<String>,
    pub remote: Option<String>,
    pub dirty: bool,
    /// Commits here and not on the branch it follows, and the other way round.
    pub ahead_behind: Option<(u32, u32)>,
}

pub async fn state(folder: &str) -> Option<State> {
    let (status, remote) = tokio::join!(
        git(folder, &["status", "--porcelain=v2", "--branch"]),
        git(folder, &["config", "--get", "remote.origin.url"]),
    );
    Some(State {
        remote,
        ..read_status(&status?)
    })
}

fn read_status(status: &str) -> State {
    let mut state = State::default();
    for line in status.lines() {
        if let Some(branch) = line.strip_prefix("# branch.head ") {
            state.branch = Some(branch.to_owned()).filter(|branch| branch != "(detached)");
        } else if let Some(counts) = line.strip_prefix("# branch.ab ") {
            let mut counts = counts
                .split(' ')
                .map(|count| count.trim_start_matches(['+', '-']).parse().ok());
            state.ahead_behind = counts.next().flatten().zip(counts.next().flatten());
        } else if !line.starts_with('#') {
            state.dirty = true;
        }
    }
    state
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
mod tests {
    use super::*;

    #[test]
    fn reads_the_status_of_a_repository() {
        let clean = "# branch.oid 1dd8\n# branch.head main";
        assert_eq!(
            read_status(clean),
            State {
                branch: Some("main".into()),
                ..State::default()
            }
        );
        let busy =
            "# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -1\n? new.txt";
        let state = read_status(busy);
        assert_eq!((state.dirty, state.ahead_behind), (true, Some((2, 1))));
        assert_eq!(read_status("# branch.head (detached)").branch, None);
    }

    #[tokio::test]
    async fn finds_the_first_folder_of_a_worktree() {
        let base = std::env::temp_dir().join(format!("paseo-git-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("repo")).unwrap();
        let base = base.canonicalize().unwrap();
        let path = |name: &str| base.join(name).to_str().unwrap().to_owned();
        assert_eq!(checkout(&path("repo")).await, Checkout::None);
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
        };
        assert_eq!(
            checkout(&path("repo")).await,
            expected("repo", "main", None)
        );
        assert_eq!(
            checkout(&worktree).await,
            expected("extra", "side", Some(path("repo")))
        );
        std::fs::remove_dir_all(&base).unwrap();
    }
}
