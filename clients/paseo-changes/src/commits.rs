//! The commits that a branch has and its base does not have.

use paseo_client::checkouts::{self, Fetched};

use crate::checkout::short;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub short_sha: String,
    /// The first line of its message.
    pub subject: String,
    /// When it was written, as the daemon tells it.
    pub written: String,
    pub is_on_remote: bool,
}

/// What is known of them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Commits {
    /// The daemon is too old to tell.
    Unsupported,
    #[default]
    Loading,
    Failed,
    Known {
        /// The base as people call it.
        base: Option<String>,
        /// The newest first.
        commits: Vec<Commit>,
    },
}

impl Commits {
    pub const fn count(&self) -> Option<usize> {
        match self {
            Self::Known { commits, .. } => Some(commits.len()),
            _ => None,
        }
    }
}

impl From<&checkouts::Commits> for Commits {
    fn from(told: &checkouts::Commits) -> Self {
        let base = told.base.as_deref().map(short);
        let own = told.commits.iter().filter(|commit| !commit.is_on_base);
        Self::Known {
            base: base
                .filter(|name| !matches!(*name, "" | "HEAD"))
                .map(String::from),
            commits: own
                .map(|commit| Commit {
                    sha: commit.about.sha.clone(),
                    short_sha: commit.about.short_sha.clone(),
                    subject: commit.about.subject.clone(),
                    written: commit.about.author_date.clone(),
                    is_on_remote: commit.about.is_on_remote,
                })
                .collect(),
        }
    }
}

/// Never [`Commits::Unsupported`], because only the daemon's features tell that.
impl From<&Fetched<checkouts::Commits>> for Commits {
    fn from(fetched: &Fetched<checkouts::Commits>) -> Self {
        match (&fetched.value, &fetched.failure) {
            (Some(told), _) => (&**told).into(),
            (None, Some(_)) => Self::Failed,
            (None, None) => Self::Loading,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use paseo_client::Failure;
    use serde_json::json;

    use super::*;

    fn known(base: &str) -> checkouts::Commits {
        let commits = [("abcdef", false), ("012345", true)].map(|(sha, is_on_base)| {
            let about = json!({
                "sha": sha, "shortSha": &sha[..3], "subject": "Start", "authorName": "A",
                "authorDate": "2026-01-01T00:00:00Z", "isOnRemote": true, "files": [],
                "isOnBase": is_on_base,
            });
            let about = serde_json::from_value(about).expect("a commit");
            checkouts::Commit { about, is_on_base }
        });
        checkouts::Commits {
            base: Some(base.into()),
            commits: commits.into(),
        }
    }

    #[test]
    fn it_has_only_the_commits_of_the_branch() {
        let commits = Commits::from(&known("refs/remotes/origin/main"));
        let Commits::Known { base, commits } = commits else {
            panic!("they are known");
        };
        assert_eq!(base.as_deref(), Some("main"));
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].sha, "abcdef");
    }

    #[test]
    fn what_was_known_stays_after_a_failure() {
        let mut fetched = Fetched::default();
        assert_eq!(Commits::from(&fetched), Commits::Loading);
        fetched.failure = Some(Failure::Closed);
        assert_eq!(Commits::from(&fetched), Commits::Failed);
        fetched.value = Some(Arc::new(known("main")));
        assert_eq!(Commits::from(&fetched).count(), Some(1));
    }
}
