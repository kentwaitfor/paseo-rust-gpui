use super::command::{Failure, run};

/// What a file next to `folder`'s other files holds in the last commit. `None` if it is not in
/// there.
pub async fn committed(folder: &str, name: &str) -> Result<Option<String>, Failure> {
    let path = format!("./{name}");
    let listed = run(folder, &["ls-tree", "--name-only", "HEAD", "--", &path]).await?;
    if listed.bytes.is_empty() {
        return Ok(None);
    }
    let shown = run(folder, &["show", &format!("HEAD:{path}")]).await?;
    shown.whole("file").map(Some)
}

#[cfg(test)]
mod tests {
    use super::super::tests::commands;
    use super::*;
    use crate::adapters::files::TestFolder;

    #[tokio::test]
    async fn reads_the_last_commit_and_not_the_folder() {
        let folder = TestFolder::new();
        let inner = folder.0.join("inner");
        std::fs::create_dir(&inner).unwrap();
        let (root, inner) = (folder.0.to_str().unwrap(), inner.to_str().unwrap());
        assert!(committed(root, "a").await.is_err());
        commands(root, &["init -q"]).await;
        assert!(committed(root, "a").await.is_err());
        commands(root, &["commit -q --allow-empty -m none"]).await;
        std::fs::write(format!("{inner}/a"), "one").unwrap();
        assert_eq!(committed(inner, "a").await.unwrap(), None);
        commands(root, &["add .", "commit -q -m one"]).await;
        std::fs::write(format!("{inner}/a"), "two").unwrap();
        assert_eq!(committed(inner, "a").await.unwrap().as_deref(), Some("one"));
        assert_eq!(committed(root, "a").await.unwrap(), None);
    }
}
