//! The pull request for a branch, whichever code host it is on.

use std::cmp::Reverse;

use crate::remotes::ProjectPath;

mod checks;
mod details;
mod gitea;
mod github;
mod gitlab;
mod looks;
mod merges;
mod merging;
mod pipelines;
mod timeline;

pub use checks::{Check, CheckResult, Checks, Run, Trait, lasted, newest};
pub use details::{Annotation, CheckDetails, Job, LogEnd, Output};
pub use gitea::GiteaFacts;
pub use github::{AutoMerge, GitHubFacts, MergeRules};
pub use gitlab::{GitLabFacts, PipelineFacts};
pub use looks::{Budget, Looks, Outcome};
pub use merges::Merges;
pub use merging::{Action, Allowed, Current, Method, NotAllowed};
pub use pipelines::{Pipeline, PipelineJob, Stage, Standing, is_running};
pub use timeline::{
    Author, Entry, Kind, NoTimeline, NoTimelineReason, Remark, Thread, Timeline, Verdict,
};

/// A pull request that somebody wants to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRequest {
    pub title: String,
    pub body: String,
    /// The branch that gets the commits.
    pub base: String,
    /// The branch that has them.
    pub head: String,
}

/// What a code host lets the user do here, as far as it is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    SignedIn,
    SignedOut,
    /// The program that talks to the host is not installed.
    NoProgram,
    /// The repository is on no other machine, or there is no branch to ask about.
    NoRemote,
    /// The host could not be asked.
    Failed,
}

/// Which pull request to look for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    /// The branch on the remote.
    pub branch: String,
    /// Who has that branch, if it is somebody else.
    pub owner: Option<String>,
    /// The commit that is checked out.
    pub commit: Option<String>,
    /// The branch that is checked out.
    pub local: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mergeable {
    Yes,
    Conflicts,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Review {
    Approved,
    ChangesRequested,
    Pending,
}

/// What only one kind of host knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Facts {
    GitHub(GitHubFacts),
    GitLab(GitLabFacts),
    /// Also for Forgejo.
    Gitea(GiteaFacts),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    pub number: Option<u64>,
    pub url: String,
    pub title: String,
    /// `open`, `closed`, `merged`, or another word of the host.
    pub state: String,
    pub is_merged: bool,
    pub is_draft: bool,
    /// The branch that gets the commits.
    pub base: String,
    /// The branch that has them.
    pub head: String,
    /// The newest of them.
    pub commit: Option<String>,
    /// Where the pull request is. `None` if its address does not say.
    pub repository: Option<ProjectPath>,
    pub mergeable: Mergeable,
    pub checks: Vec<Check>,
    /// How the host says that all of them went. `None` if it leaves that to us.
    pub said_of_checks: Option<Checks>,
    pub review: Option<Review>,
    pub facts: Option<Facts>,
}

impl PullRequest {
    pub fn is_open(&self) -> bool {
        self.state == "open"
    }

    pub fn has_running_checks(&self) -> bool {
        let runs = |check: &Check| check.result == CheckResult::Pending;
        self.checks_together() == Checks::Pending || self.checks.iter().any(runs)
    }

    pub fn checks_together(&self) -> Checks {
        let said = self.said_of_checks;
        said.unwrap_or_else(|| Checks::of(&self.checks))
    }
}

/// A pull request that may be the one for a branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub pull_request: PullRequest,
    /// Who has the branch.
    pub owner: Option<String>,
    pub updated_at: String,
}

/// The pull request for a branch: best an open one, then the one with this very commit, then the newest. With an
/// `owner`, only one of theirs counts.
pub fn pick(
    candidates: Vec<Candidate>,
    branch: &str,
    owner: Option<&str>,
    commit: Option<&str>,
) -> Option<Candidate> {
    let fits = |one: &Candidate| {
        let request = &one.pull_request;
        request.head == branch
            && request.repository.is_some()
            && owner.is_none_or(|owner| one.owner.as_deref() == Some(owner))
    };
    let mut fitting: Vec<_> = candidates.into_iter().filter(fits).collect();
    fitting.sort_by_cached_key(|one| {
        let has_commit = commit.is_some() && one.pull_request.commit.as_deref() == commit;
        Reverse((
            one.pull_request.is_open(),
            has_commit,
            one.updated_at.clone(),
            one.pull_request.number,
        ))
    });
    fitting.into_iter().next()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn pull_request(number: u64, state: &str) -> PullRequest {
        PullRequest {
            number: Some(number),
            url: format!("https://code.example/team/app/pull/{number}"),
            title: String::new(),
            state: state.into(),
            is_merged: state == "merged",
            is_draft: false,
            base: "main".into(),
            head: "work".into(),
            commit: Some(format!("c{number}")),
            repository: ProjectPath::read("team/app"),
            mergeable: Mergeable::Unknown,
            checks: vec![],
            said_of_checks: None,
            review: None,
            facts: None,
        }
    }

    fn candidate(number: u64, state: &str, owner: &str, day: u32) -> Candidate {
        Candidate {
            pull_request: pull_request(number, state),
            owner: Some(owner.into()),
            updated_at: format!("2026-01-{day:02}T00:00:00Z"),
        }
    }

    #[test]
    fn the_best_candidate_wins() {
        let all = || {
            vec![
                candidate(1, "closed", "kim", 1),
                candidate(2, "merged", "kim", 9),
                candidate(3, "open", "lee", 2),
                candidate(4, "closed", "kim", 9),
            ]
        };
        let picked = |all, owner, commit| {
            pick(all, "work", owner, commit).and_then(|it| it.pull_request.number)
        };
        assert_eq!(picked(all(), None, None), Some(3));
        assert_eq!(picked(all(), Some("kim"), None), Some(4));
        assert_eq!(picked(all(), Some("kim"), Some("c1")), Some(1));
        assert_eq!(picked(all(), Some("Kim"), None), None);
        assert_eq!(pick(all(), "other", None, None), None);
        let mut nowhere = all();
        nowhere[2].pull_request.repository = None;
        assert_eq!(picked(nowhere, None, None), Some(4));
    }
}
