use super::Places;
use super::branches::NotDone;
use super::command::Call;

/// Puts files back as they were in the last commit, and deletes those that no commit has.
pub async fn discard(folder: &str, paths: &[String]) -> Result<(), NotDone> {
    let missing = || NotDone::NoRepository(folder.to_owned());
    let root = Places::of(folder).await.ok_or_else(missing)?.root;
    if paths.is_empty() {
        return Ok(());
    }
    // Nothing in the names has a meaning of its own.
    let git = async |args: &[&str], paths: &[String]| {
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let call = Call::new(&root, &["--literal-pathspecs"]).and(args);
        let printed = call.and(&["--"]).and(&paths).changes().run().await?;
        printed.whole("File status")
    };
    if git(&["reset", "-q", "HEAD"], paths).await.is_err() {
        // Without a commit there is nothing to go back to, but the files can leave the index.
        let forget = ["rm", "--cached", "-r", "-q", "--ignore-unmatch"];
        git(&forget, paths).await?;
    }
    let status = ["status", "--porcelain=v1", "-z", "--untracked-files=normal"];
    let (changed, new) = read(&git(&status, paths).await?);
    if !changed.is_empty() {
        git(&["checkout", "-q"], &changed).await?;
    }
    if !new.is_empty() {
        git(&["clean", "-fd", "-q"], &new).await?;
    }
    Ok(())
}

/// The changed files, and those that Git does not know.
fn read(status: &str) -> (Vec<String>, Vec<String>) {
    let (mut changed, mut new) = (Vec::new(), Vec::new());
    let mut entries = status.split('\0');
    while let Some(entry) = entries.next() {
        let Some((state, path)) = entry.split_at_checked(3) else {
            continue;
        };
        if state.starts_with(['R', 'C']) {
            // The name before comes next.
            entries.next();
        }
        match state {
            _ if path.is_empty() => {}
            "?? " => new.push(path.to_owned()),
            _ => changed.push(path.to_owned()),
        }
    }
    (changed, new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;

    #[test]
    fn reads_the_state_of_files() {
        let (changed, new) = read(" M a b\0R  new\0old\0?? c\0");
        assert_eq!(
            (changed, new),
            (vec!["a b".into(), "new".into()], vec!["c".into()])
        );
    }

    #[tokio::test]
    async fn only_the_named_files_go_back() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        let write = |name: &str, text: &str| fs_write(&folder, name, text);
        for name in ["a", "b", "gone"] {
            write(name, "old");
        }
        commands(path, &["init -q", "add .", "commit -q -m a", "rm -q gone"]).await;
        for name in ["a", "b", "new", "*"] {
            write(name, "new");
        }
        commands(path, &["add a new"]).await;
        let names = ["a", "gone", "new", "*"].map(str::to_owned);
        discard(path, &names).await.unwrap();
        let read = |name: &str| std::fs::read_to_string(folder.0.join(name)).ok();
        assert_eq!(read("a").as_deref(), Some("old"));
        assert_eq!(read("b").as_deref(), Some("new"));
        assert_eq!(read("gone").as_deref(), Some("old"));
        assert_eq!((read("new"), read("*")), (None, None));
    }

    fn fs_write(folder: &TestFolder, name: &str, text: &str) {
        std::fs::write(folder.0.join(name), text).unwrap();
    }

    #[tokio::test]
    async fn new_files_also_go_without_a_commit() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        fs_write(&folder, "a", "a");
        commands(path, &["init -q", "add ."]).await;
        discard(path, &["a".into()]).await.unwrap();
        assert!(!folder.0.join("a").exists());
    }
}
