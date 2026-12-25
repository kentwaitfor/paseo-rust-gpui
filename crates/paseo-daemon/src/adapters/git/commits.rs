use paseo_core::git::{Commit, Compared, History, Named, OF_BASE, Refs};

use super::command::{Failure, run};
use super::report::{distance, moving};
use super::{git, read_refs};

/// The commits of a checkout. There are none without a branch.
pub async fn commits(folder: &str) -> Result<History, Failure> {
    let Some(branch) = branch(folder).await else {
        return Ok(History::default());
    };
    let refs = read_refs(folder).await?;
    let base = compared(folder, &refs, &branch).await;
    let mut history = History::default();
    let mut shared = Some("HEAD".to_owned());
    if let Some(base) = base {
        let since = format!("{}..HEAD", base.reference);
        let left = ["merge-base", &base.reference, "HEAD"];
        let (own, left) = tokio::join!(log(folder, &since, None), git(folder, &left));
        (history.own, shared) = (own?, left);
        history.base = Some(base.name);
    }
    if let Some(shared) = shared {
        history.of_base = log(folder, &shared, Some(OF_BASE)).await?;
    }
    if !history.own.is_empty() || !history.of_base.is_empty() {
        let unpushed = run(folder, &["rev-list", "HEAD", "--not", "--remotes"]).await?;
        history.unpushed = unpushed.text().lines().map(str::to_owned).collect();
    }
    Ok(history)
}

/// The branch that is checked out or being rebased. `None` if it has no commit yet.
async fn branch(folder: &str) -> Option<String> {
    git(folder, &["rev-parse", "--verify", "--quiet", "HEAD"]).await?;
    match git(folder, &["symbolic-ref", "--quiet", "HEAD"]).await {
        Some(name) => name.strip_prefix("refs/heads/").map(str::to_owned),
        None => moving(&git(folder, &["rev-parse", "--absolute-git-dir"]).await?),
    }
}

/// What the commits of a branch are compared with. `None` on the base branch.
async fn compared(folder: &str, refs: &Refs, branch: &str) -> Option<Named> {
    let base = refs.base(None)?;
    if !base.is_apart_from(branch) {
        return None;
    }
    newest(folder, refs.compared(&base.branch)?).await.ok()
}

/// The local branch, unless the one of `origin` has more commits of its own.
pub(super) async fn newest(folder: &str, compared: Compared) -> Result<Named, Failure> {
    let (local, origin) = match compared {
        Compared::With(only) => return Ok(only),
        Compared::Newest { local, origin } => (local, origin),
    };
    let both = format!("{}...{}", local.reference, origin.reference);
    let counts = run(folder, &["rev-list", "--left-right", "--count", &both]).await?;
    let counts = distance(&counts.text()).unwrap_or_default();
    Ok(match counts.ahead > counts.behind {
        true => origin,
        false => local,
    })
}

async fn log(folder: &str, from: &str, most: Option<usize>) -> Result<Vec<Commit>, Failure> {
    let most = most.map(|most| format!("--max-count={most}"));
    let mut args = vec!["log", from];
    args.extend(most.as_deref());
    args.extend(Commit::ARGS);
    let printed = run(folder, &args).await?.whole("Commit history")?;
    Ok(Commit::read(&printed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    #[tokio::test]
    async fn lists_what_a_branch_added_and_then_its_base() {
        let base = TestFolder::new();
        let path = base.0.to_str().unwrap();
        assert_eq!(commits(path).await.unwrap(), History::default());
        commands(
            path,
            &[
                "init -q -b main",
                "commit -q --allow-empty -m one",
                "commit -q --allow-empty -m two",
            ],
        )
        .await;
        let subjects = |commits: &[Commit]| -> Vec<String> {
            commits
                .iter()
                .map(|commit| commit.subject.clone())
                .collect()
        };
        let found = commits(path).await.unwrap();
        assert_eq!((found.base, found.own.len()), (None, 0));
        assert_eq!(subjects(&found.of_base), ["two", "one"]);

        commands(
            path,
            &["switch -q -c side", "commit -q --allow-empty -m three"],
        )
        .await;
        let found = commits(path).await.unwrap();
        assert_eq!(found.base.as_deref(), Some("main"));
        assert_eq!(subjects(&found.own), ["three"]);
        assert_eq!(subjects(&found.of_base), ["two", "one"]);
        assert_eq!(found.unpushed.len(), 3);
    }
}
