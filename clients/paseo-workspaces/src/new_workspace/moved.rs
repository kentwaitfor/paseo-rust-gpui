//! Where a folder is after its workspace was copied.

fn is_from_windows(path: &str) -> bool {
    let mut letters = path.bytes();
    letters
        .next()
        .is_some_and(|drive| drive.is_ascii_alphabetic())
        && letters.next() == Some(b':')
        && letters.next() == Some(b'/')
}

/// The same folder below `to` that `folder` is below `from`, or `to` itself for any other one.
pub fn moved(folder: &str, from: Option<&str>, to: &str) -> String {
    let plain = |path: &str| {
        path.trim()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_owned()
    };
    let to = to.trim();
    let from = from.filter(|from| !from.trim().is_empty());
    let Some(from) = from.filter(|_| !folder.trim().is_empty()) else {
        return to.into();
    };
    let (folder, from) = (plain(folder), plain(from));
    let ignores_case = is_from_windows(&folder) || is_from_windows(&from);
    let is_same = |a: &str, b: &str| {
        if ignores_case {
            a.to_lowercase() == b.to_lowercase()
        } else {
            a == b
        }
    };
    let below = folder
        .split_at_checked(from.len())
        .filter(|(start, _)| is_same(start, &from))
        .and_then(|(_, rest)| rest.strip_prefix('/'));
    let Some(below) = below else {
        return to.into();
    };
    let has_backslashes = to.contains('\\') && !to.contains('/');
    let start = to.trim_end_matches(['/', '\\']);
    let parts = std::iter::once(start).chain(below.split('/'));
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    parts.join(if has_backslashes { "\\" } else { "/" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_below_goes_along() {
        assert_eq!(moved("/app", Some("/"), "/trees/fork"), "/trees/fork/app");
        assert_eq!(
            moved("/repo/packages/app/", Some("/repo"), "/trees/fork/"),
            "/trees/fork/packages/app"
        );
        let own = moved(
            r"c:\Repo\packages\app",
            Some(r"C:\Repo"),
            r"D:\Worktrees\fork",
        );
        assert_eq!(own, r"D:\Worktrees\fork\packages\app");
    }

    #[test]
    fn any_other_folder_becomes_the_whole_one() {
        for (folder, from) in [
            ("/repo", Some("/repo/")),
            ("/other/app", Some("/repo")),
            ("/repository/app", Some("/repo")),
            ("/Repo/app", Some("/repo")),
            ("/repo/app", None),
            ("", Some("/repo")),
        ] {
            assert_eq!(moved(folder, from, "/trees/fork"), "/trees/fork");
        }
    }
}
