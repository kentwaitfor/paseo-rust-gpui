use std::fmt;

use super::{Config, HEADS, PUBLISH_REMOTE};

/// A branch on a remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub remote: String,
    pub branch: String,
}

/// Where a push sends the current branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Push {
    /// The user chose a remote and a branch for pushes.
    Configured(Place),
    /// To the branch that this one follows.
    Upstream(Place),
    /// The same, but only if a plain `git push` would go there too. Only Git can say so.
    IfGitAgrees(Place),
    /// To `origin` under its own name, and it follows that branch from then on.
    Publish,
    Refused(Refusal),
}

/// Why a push is left to the user. The text is for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    NoRemote,
    OtherName { branch: String, follows: Place },
    GitDisagrees { branch: String, follows: Place },
    OtherRemote(String),
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.remote, self.branch)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let by_hand = "Push it from a terminal instead.";
        match self {
            Self::NoRemote => write!(f, "Remote '{PUBLISH_REMOTE}' is not configured."),
            Self::OtherName { branch, follows } => write!(
                f,
                "Push did not send '{branch}' to '{follows}' because the branch names differ. {by_hand}"
            ),
            Self::GitDisagrees { branch, follows } => write!(
                f,
                "Push did not send '{branch}' to '{follows}' because Git's push settings do not confirm that destination. {by_hand}"
            ),
            Self::OtherRemote(remote) => write!(
                f,
                "Git is set to push this branch to '{remote}', so Push did not publish it to '{PUBLISH_REMOTE}'. {by_hand}"
            ),
        }
    }
}

impl Push {
    /// The remote that gets the branch. `git_agrees` says where a plain `git push` goes.
    pub fn remote(self, git_agrees: bool) -> Option<String> {
        match self {
            Self::Configured(place) | Self::Upstream(place) => Some(place.remote),
            Self::IfGitAgrees(place) => git_agrees.then_some(place.remote),
            Self::Publish => Some(PUBLISH_REMOTE.to_owned()),
            Self::Refused(_) => None,
        }
    }
}

/// Where a push sends `branch`. `is_ours` if Paseo made the worktree for it, and so set up its remote.
pub fn push(config: &Config, branch: &str, is_ours: bool) -> Push {
    let has_origin = config.of_remote(PUBLISH_REMOTE, "url").is_some();
    if let Some(place) = configured(config, branch).filter(|_| has_origin || is_ours) {
        return Push::Configured(place);
    }
    if !has_origin {
        return without_origin(config, branch);
    }
    if let Some(place) = upstream(config, branch) {
        return Push::Upstream(place);
    }
    let remote = config.of_branch(branch, "remote");
    // It follows something that is not on a remote, such as a local branch.
    if remote.is_some() && config.of_branch(branch, "merge").is_some() {
        return Push::Publish;
    }
    let remote = config
        .of_branch(branch, "pushRemote")
        .or(config.get("remote.pushDefault"))
        .or(remote);
    match remote {
        Some(remote) if remote != PUBLISH_REMOTE && !is_ours => {
            Push::Refused(Refusal::OtherRemote(remote.to_owned()))
        }
        _ => Push::Publish,
    }
}

/// Without `origin`, a branch only goes where it certainly belongs. One that follows a branch of
/// another name often follows a shared one, which must not get its commits.
fn without_origin(config: &Config, branch: &str) -> Push {
    let Some(follows) = upstream(config, branch) else {
        return Push::Refused(Refusal::NoRemote);
    };
    let branch = branch.to_owned();
    if follows.branch != branch {
        return Push::Refused(Refusal::OtherName { branch, follows });
    }
    // Git then only sends the branch if the remote still has it, which this copy cannot know.
    if config.get("push.default") == Some("matching") {
        return Push::Refused(Refusal::GitDisagrees { branch, follows });
    }
    Push::IfGitAgrees(follows)
}

fn configured(config: &Config, branch: &str) -> Option<Place> {
    let remote = config.of_branch(branch, "pushRemote")?;
    let target = config.of_remote(remote, "push")?;
    let target = target.strip_prefix('+').unwrap_or(target);
    place(config, remote, target.strip_prefix("HEAD:")?)
}

fn upstream(config: &Config, branch: &str) -> Option<Place> {
    let remote = config.of_branch(branch, "remote")?;
    place(config, remote, config.of_branch(branch, "merge")?)
}

fn place(config: &Config, remote: &str, reference: &str) -> Option<Place> {
    let branch = reference.strip_prefix(HEADS)?.trim();
    let known = !branch.is_empty() && config.of_remote(remote, "url").is_some();
    known.then(|| Place {
        remote: remote.to_owned(),
        branch: branch.to_owned(),
    })
}

/// The remote that a pull fetches `branch` from. It is `.` if the branch follows a local one.
pub fn pull_remote<'a>(config: &'a Config, branch: &str) -> Option<&'a str> {
    let remote = config.of_branch(branch, "remote")?;
    config.of_branch(branch, "merge").map(|_| remote)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "remote.origin.url\no\0";
    const FORK: &str = "remote.fork.url\nf\0";

    fn place(remote: &str, branch: &str) -> Place {
        Place {
            remote: remote.into(),
            branch: branch.into(),
        }
    }

    fn target(parts: &[&str]) -> Push {
        push(&Config::read(&parts.concat()), "a", false)
    }

    fn follows(remote: &str, branch: &str) -> String {
        format!("branch.a.remote\n{remote}\0branch.a.merge\nrefs/heads/{branch}\0")
    }

    #[test]
    fn a_new_branch_is_published() {
        assert_eq!(target(&[ORIGIN]), Push::Publish);
        assert_eq!(target(&[ORIGIN, &follows(".", "main")]), Push::Publish);
    }

    #[test]
    fn a_branch_goes_where_it_came_from() {
        let up = follows("fork", "b");
        assert_eq!(
            target(&[ORIGIN, FORK, &up]),
            Push::Upstream(place("fork", "b"))
        );
        let set = "branch.a.pushRemote\nfork\0remote.fork.push\n+HEAD:refs/heads/c\0";
        let configured = Push::Configured(place("fork", "c"));
        assert_eq!(target(&[ORIGIN, FORK, &up, set]), configured);
    }

    #[test]
    fn a_fork_is_not_published_to_origin() {
        let refused = Push::Refused(Refusal::OtherRemote("fork".into()));
        assert_eq!(
            target(&[ORIGIN, FORK, "remote.pushDefault\nfork\0"]),
            refused
        );
    }

    #[test]
    fn without_origin_a_branch_only_goes_to_its_own_name() {
        assert_eq!(target(&[]), Push::Refused(Refusal::NoRemote));
        let other = target(&[FORK, &follows("fork", "main")]);
        assert_eq!(other.clone().remote(true), None);
        let Push::Refused(refusal) = other else {
            panic!("it goes to {other:?}");
        };
        assert_eq!(
            refusal.to_string(),
            "Push did not send 'a' to 'fork/main' because the branch names differ. Push it from a terminal instead."
        );
        let same = target(&[FORK, &follows("fork", "a")]);
        assert_eq!(same, Push::IfGitAgrees(place("fork", "a")));
        assert_eq!(same.clone().remote(false), None);
        assert_eq!(same.remote(true).as_deref(), Some("fork"));
        let matching = target(&[FORK, &follows("fork", "a"), "push.default\nmatching\0"]);
        assert_eq!(matching.remote(true), None);
    }

    #[test]
    fn a_pull_needs_both_settings() {
        let config = Config::read(&follows("fork", "b"));
        assert_eq!(pull_remote(&config, "a"), Some("fork"));
        let half = Config::read("branch.a.remote\nfork\0");
        assert_eq!(pull_remote(&half, "a"), None);
    }
}
