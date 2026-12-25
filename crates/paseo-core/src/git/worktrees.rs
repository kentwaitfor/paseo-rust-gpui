/// One of the folders that a repository is checked out in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Worktree {
    pub path: String,
    /// `None` if a commit is checked out, and no branch.
    pub branch: Option<String>,
    pub head: Option<String>,
}

impl Worktree {
    /// Reads `git worktree list --porcelain -z`. Leaves out a repository without files of its own,
    /// and folders that Git knows to be gone.
    pub fn read(printed: &str) -> Vec<Self> {
        let mut found = Vec::new();
        for entry in printed.split("\0\0") {
            let mut worktree = Self::default();
            let mut is_usable = true;
            for line in entry.split('\0') {
                let (key, value) = line.split_once(' ').unwrap_or((line, ""));
                match key {
                    "worktree" => worktree.path = value.to_owned(),
                    "branch" => {
                        let branch = value.strip_prefix(super::HEADS).unwrap_or(value);
                        worktree.branch = Some(branch.to_owned());
                    }
                    "HEAD" => worktree.head = Some(value.to_owned()),
                    "bare" | "prunable" => is_usable = false,
                    _ => {}
                }
            }
            if is_usable && !worktree.path.is_empty() {
                found.push(worktree);
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_folders_that_can_be_used() {
        let printed = "worktree /r/x.git\0bare\0\0\
            worktree /a b\nc\0HEAD 1\0branch refs/heads/feature/a\0\0\
            worktree /d\0HEAD 2\0detached\0locked why\0\0\
            worktree /gone\0HEAD 3\0detached\0prunable it is not there\0\0";
        let worktree = |path: &str, branch: Option<&str>, head: &str| Worktree {
            path: path.into(),
            branch: branch.map(Into::into),
            head: Some(head.into()),
        };
        assert_eq!(
            Worktree::read(printed),
            [
                worktree("/a b\nc", Some("feature/a"), "1"),
                worktree("/d", None, "2")
            ]
        );
    }
}
