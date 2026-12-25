//! Which files in the folders of Git itself say something about a checkout.

use super::{HEADS, REMOTES, Upstream};

/// The parts of a Git folder that say nothing about a checkout, and that change a lot.
pub const SILENT: [&str; 4] = ["hooks", "logs", "objects", "rr-cache"];

/// The branches that somebody wants to hear about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Followed {
    All,
    /// By their full names.
    Only(Vec<String>),
}

impl Default for Followed {
    fn default() -> Self {
        Self::Only(Vec::new())
    }
}

impl Followed {
    /// The branches that a checkout depends on. `base` and `upstream` are what the checkout is compared with.
    pub fn new(branch: Option<&str>, base: Option<&str>, upstream: &Upstream) -> Self {
        let branch = branch.map(|branch| format!("{HEADS}{branch}"));
        let upstream = match upstream {
            Upstream::Tracked { reference, .. } => Some(reference.clone()),
            _ => None,
        };
        let base = base.map(str::to_owned);
        Self::Only([branch, base, upstream].into_iter().flatten().collect())
    }

    /// Whether a change of this file can mean something new. The path starts in the folder that all
    /// worktrees of the repository share. `is_first` is for the checkout that has no other folder.
    pub fn is_told_by_shared(&self, path: &str, is_first: bool) -> bool {
        if path.ends_with(".lock") {
            return false;
        }
        match path {
            "index" | "HEAD" | "paseo/worktree.json" => is_first,
            "packed-refs" | "config" | "info/attributes" => true,
            // Another branch can become the base only through the remote, or together with a
            // change of the settings.
            _ if path.starts_with(HEADS) => match self {
                Self::All => true,
                Self::Only(names) => names.iter().any(|name| name == path),
            },
            _ => ["refs/tags/", "reftable/", REMOTES]
                .iter()
                .any(|above| path.starts_with(above)),
        }
    }

    /// The same for the folder that only this worktree has.
    pub fn is_told_by_own(path: &str) -> bool {
        matches!(
            path,
            "index" | "HEAD" | "config.worktree" | "paseo/worktree.json"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::Distance;

    #[test]
    fn only_files_that_say_something_count() {
        let upstream = Upstream::Tracked {
            reference: "refs/heads/next".into(),
            distance: Distance::default(),
        };
        let followed = Followed::new(Some("a/b"), Some("refs/heads/main"), &upstream);
        for (path, first, other) in [
            ("index", true, false),
            ("HEAD", true, false),
            ("index.lock", false, false),
            ("refs/heads/a/b", true, true),
            ("refs/heads/main", true, true),
            ("refs/heads/next", true, true),
            ("refs/heads/a", false, false),
            ("refs/heads/a/b.lock", false, false),
            ("refs/remotes/origin/x", true, true),
            ("refs/tags/v1", true, true),
            ("packed-refs", true, true),
            ("reftable/tables.list", true, true),
            ("config", true, true),
            ("worktrees/x/HEAD", false, false),
            ("COMMIT_EDITMSG", false, false),
            ("FETCH_HEAD", false, false),
        ] {
            assert_eq!(followed.is_told_by_shared(path, true), first, "{path}");
            assert_eq!(followed.is_told_by_shared(path, false), other, "{path}");
        }
        assert!(Followed::All.is_told_by_shared("refs/heads/a", false));
        assert!(Followed::is_told_by_own("HEAD") && !Followed::is_told_by_own("ORIG_HEAD"));
    }
}
