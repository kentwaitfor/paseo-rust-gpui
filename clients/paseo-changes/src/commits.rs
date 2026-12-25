//! The commits that a branch has and its base does not have.

use paseo_protocol::CheckoutCommitsListResponsePayload as Answered;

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

impl From<&Answered> for Commits {
    fn from(payload: &Answered) -> Self {
        if payload.error.is_some() {
            return Self::Failed;
        }
        // Without this nobody knows whose commits these are.
        if payload.commits.iter().any(|told| told.is_on_base.is_none()) {
            return Self::Failed;
        }
        let own = payload
            .commits
            .iter()
            .filter(|told| told.is_on_base != Some(true));
        let base = payload.base_ref.as_deref().map(short);
        Self::Known {
            base: base
                .filter(|name| !matches!(*name, "" | "HEAD"))
                .map(String::from),
            commits: own
                .map(|told| Commit {
                    sha: told.sha.clone(),
                    short_sha: told.short_sha.clone(),
                    subject: told.subject.clone(),
                    written: told.author_date.clone(),
                    is_on_remote: told.is_on_remote,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(base: &str, error: bool, on_base: [Option<bool>; 2]) -> Commits {
        let commits = on_base.map(|is_on_base| {
            let mut commit = json!({
                "sha": "abcdef", "shortSha": "abc", "subject": "Start", "authorName": "A",
                "authorDate": "2026-01-01T00:00:00Z", "isOnRemote": true, "files": [],
            });
            if let Some(is_on_base) = is_on_base {
                commit["isOnBase"] = json!(is_on_base);
            }
            commit
        });
        let payload = json!({
            "cwd": "/a", "baseRef": base, "commits": commits, "requestId": "1",
            "error": error.then(|| json!({"code": "UNKNOWN", "message": "no"})),
        });
        Commits::from(&serde_json::from_value::<Answered>(payload).expect("an answer"))
    }

    #[test]
    fn it_has_only_the_commits_of_the_branch() {
        let commits = read("refs/remotes/origin/main", false, [Some(false), Some(true)]);
        assert_eq!(commits.count(), Some(1));
        let Commits::Known { base, .. } = commits else {
            panic!("they are known");
        };
        assert_eq!(base.as_deref(), Some("main"));
    }

    #[test]
    fn without_all_facts_it_has_none() {
        assert_eq!(read("main", true, [Some(false); 2]), Commits::Failed);
        assert_eq!(read("main", false, [Some(false), None]), Commits::Failed);
    }
}
