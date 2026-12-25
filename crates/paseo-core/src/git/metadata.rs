//! Which files in the folders of Git itself say something about a checkout.

use super::refs::USUAL;
use super::{HEADS, REMOTES, Upstream};

/// The parts of a Git folder that say nothing about a checkout, and that change a lot.
pub const SILENT: [&str; 4] = ["hooks", "logs", "objects", "rr-cache"];

/// The branches that somebody wants to hear about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Followed {
    All,
    Only {
        /// Their full names.
        names: Vec<String>,
        /// One of a remote is among them, but nobody knows which.
        or_any_of_a_remote: bool,
    },
}

impl Default for Followed {
    fn default() -> Self {
        Self::Only {
            names: Vec::new(),
            or_any_of_a_remote: true,
        }
    }
}

impl Followed {
    /// The branches that a checkout depends on. `bases` and `upstream` are what the checkout is compared with.
    pub fn new<'a>(
        branch: Option<&str>,
        bases: impl IntoIterator<Item = &'a str>,
        upstream: &Upstream,
    ) -> Self {
        let mut names: Vec<String> = bases.into_iter().map(str::to_owned).collect();
        names.extend(branch.map(|branch| format!("{HEADS}{branch}")));
        if let Upstream::Tracked { reference, .. } = upstream {
            names.push(reference.clone());
        }
        Self::Only {
            names,
            or_any_of_a_remote: matches!(upstream, Upstream::Gone | Upstream::Unknown),
        }
    }

    /// Whether a branch of a remote can mean something new. It can also take the place of a branch
    /// with the same name. `path` can be a folder: what comes into a new one may not be told.
    fn has_of_a_remote(&self, path: &str) -> bool {
        let Self::Only {
            names,
            or_any_of_a_remote: false,
        } = self
        else {
            return true;
        };
        // The name of a remote can have a `/`, so more can match than has to.
        let is_called = |name: &str| {
            let mut folders = name.match_indices('/').map(|(at, _)| &name[..at]);
            let ends = |name| {
                let above = path.strip_suffix(name);
                above.is_some_and(|above: &str| above.ends_with('/'))
            };
            ends(name) || folders.any(ends)
        };
        let is_a_remote = !path[REMOTES.len()..].contains('/');
        is_a_remote
            || ["HEAD"].into_iter().chain(USUAL).any(is_called)
            || names.iter().any(|name| {
                let there = name.strip_prefix(REMOTES);
                let short = there.and_then(|name| Some(name.split_once('/')?.1));
                name == path || short.or(name.strip_prefix(HEADS)).is_some_and(is_called)
            })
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
                Self::Only { names, .. } => names.iter().any(|name| name == path),
            },
            _ if path.starts_with(REMOTES) => self.has_of_a_remote(path),
            _ => ["refs/tags/", "reftable/"]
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
        let followed = Followed::new(Some("a/b"), ["refs/heads/main"], &upstream);
        for (path, first, other) in [
            ("index", true, false),
            ("HEAD", true, false),
            ("index.lock", false, false),
            ("refs/heads/a/b", true, true),
            ("refs/heads/main", true, true),
            ("refs/heads/next", true, true),
            ("refs/heads/a", false, false),
            ("refs/heads/a/b.lock", false, false),
            ("refs/remotes/origin/x", false, false),
            ("refs/remotes/origin/b", false, false),
            ("refs/remotes/origin", true, true),
            ("refs/remotes/origin/a", true, true),
            ("refs/remotes/origin/a/b", true, true),
            ("refs/remotes/fork/next", true, true),
            ("refs/remotes/team/fork/main", true, true),
            ("refs/remotes/origin/master", true, true),
            ("refs/remotes/origin/HEAD", true, true),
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
        let lost = Followed::new(Some("a"), [], &Upstream::Gone);
        assert!(lost.is_told_by_shared("refs/remotes/origin/x", false));
        assert!(!lost.is_told_by_shared("refs/heads/x", false));
        assert!(Followed::All.is_told_by_shared("refs/heads/a", false));
        assert!(Followed::is_told_by_own("HEAD") && !Followed::is_told_by_own("ORIG_HEAD"));
    }
}
