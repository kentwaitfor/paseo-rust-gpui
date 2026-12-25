use super::branches::{NotDone, need_repository};
use super::merging::change;

/// Commits what the user chose for it, or `all` changes of the repository.
pub async fn commit(folder: &str, message: &str, all: bool) -> Result<(), NotDone> {
    need_repository(folder).await?;
    if all {
        change(folder, &["add", "-A"]).await?;
    }
    Ok(change(folder, &["commit", "-m", message]).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::git;
    use crate::adapters::git::tests::commands;

    #[tokio::test]
    async fn commits_everything_or_only_what_was_chosen() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        let missing = commit(path, "a", true).await.unwrap_err();
        assert!(matches!(missing, NotDone::NoRepository(_)));
        let named = ["config user.name T", "config user.email t@example.com"];
        commands(path, &["init -q", named[0], named[1]]).await;
        for name in ["a", "b"] {
            std::fs::write(folder.0.join(name), name).unwrap();
        }
        commands(path, &["add a"]).await;
        commit(path, "-m only a", false).await.unwrap();
        let status = async || git(path, &["status", "--porcelain"]).await;
        assert_eq!(status().await.as_deref(), Some("?? b"));
        let inner = folder.0.join("inner");
        std::fs::create_dir(&inner).unwrap();
        commit(inner.to_str().unwrap(), "both", true).await.unwrap();
        assert_eq!(status().await.as_deref(), Some(""));
        let subjects = git(path, &["log", "--format=%s"]).await;
        assert_eq!(subjects.as_deref(), Some("both\n-m only a"));
        assert!(commit(path, "none", true).await.is_err());
    }
}
