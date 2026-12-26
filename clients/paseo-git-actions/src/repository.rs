//! What Git says about the folder of a workspace.

use paseo_client::checkouts::{BaseBranch, CheckoutStatus, UpstreamState as State};

/// The branch of the same name on the other side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upstream {
    Tracked,
    /// The branch was never pushed.
    None,
    /// It was deleted there.
    Gone,
    Unknown,
}

/// What a branch goes back to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Base {
    /// The reference as Git spells it, or a name to show from an older daemon.
    pub name: Option<String>,
    /// The folder is on its base, so there is nothing to merge.
    pub is_current: bool,
    /// The branch can be merged into it on this machine.
    pub takes_merges: bool,
    /// How many commits the branch has that its base does not have.
    pub ahead: u64,
    /// The other way round.
    pub behind: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    /// The daemon could not read everything.
    pub is_broken: bool,
    pub is_dirty: bool,
    /// Paseo made this folder for the workspace.
    pub is_own_worktree: bool,
    pub base: Base,
    pub upstream: Upstream,
    /// Commits that the other side does not have, if anybody can tell.
    pub ahead: Option<u64>,
    /// Commits that only the other side has.
    pub behind: Option<u64>,
    pub can_pull: bool,
    pub can_push: bool,
}

impl Base {
    /// As people call it.
    pub fn label(&self) -> &str {
        let Some(name) = self.name.as_deref().filter(|name| !name.is_empty()) else {
            return "base";
        };
        let places = ["refs/heads/", "refs/remotes/"];
        let short = places.iter().find_map(|place| name.strip_prefix(place));
        let short = short.unwrap_or(name).trim();
        short.strip_prefix("origin/").unwrap_or(short)
    }

    pub(crate) fn is_known(&self) -> bool {
        self.name.as_deref().is_some_and(|name| !name.is_empty())
    }
}

/// Whether the branch is its own base, and whether it can be merged into it.
fn relation(
    current: Option<&str>,
    base: Option<&str>,
    told: Option<&Option<BaseBranch>>,
) -> (bool, bool) {
    let Some(current) = current.filter(|current| !current.is_empty()) else {
        return (false, false);
    };
    match told {
        Some(None) => (false, false),
        Some(Some(base)) => {
            let is_near = matches!(base.remote.as_deref(), None | Some("origin"));
            (base.is_current, is_near && base.branch != current)
        }
        // Daemons before 0.19.2 only tell the reference.
        None => match base.filter(|base| !base.is_empty()) {
            None => (false, false),
            Some(base) => (is_older_base(current, base), takes_older(current, base)),
        },
    }
}

fn is_older_base(current: &str, base: &str) -> bool {
    match base.strip_prefix("refs/heads/") {
        Some(branch) => branch == current,
        None if base.starts_with("refs/") => false,
        None => base.strip_prefix("origin/").unwrap_or(base) == current,
    }
}

fn takes_older(current: &str, base: &str) -> bool {
    if base.starts_with("refs/remotes/") && !base.starts_with("refs/remotes/origin/") {
        return false;
    }
    let places = ["refs/heads/", "refs/remotes/origin/", "origin/"];
    let branch = places.iter().find_map(|place| base.strip_prefix(place));
    branch.unwrap_or(base) != current
}

impl Repository {
    /// None if the folder is in no repository.
    pub fn of(status: &CheckoutStatus) -> Option<Self> {
        let git = status.git.as_ref()?;
        let is_own = git.is_paseo_worktree;
        let (current, name) = (git.branch.as_deref(), git.base.clone());
        let (is_current, takes_merges) =
            relation(current, name.as_deref(), git.base_branch.as_ref());
        let counts = git.ahead_behind.as_ref();
        let upstream = match git.upstream_state {
            Some(State::Tracked) => Upstream::Tracked,
            Some(State::None) => Upstream::None,
            Some(State::Gone) => Upstream::Gone,
            Some(State::Unknown) => Upstream::Unknown,
            // Daemons before 0.17.4 tell the same for a branch that was never pushed and for one
            // that was deleted. Of a worktree of Paseo the first is known.
            None if git.ahead_of_upstream.is_some() => Upstream::Tracked,
            None if is_own => Upstream::None,
            None => Upstream::Unknown,
        };
        let (can_pull, can_push) = match (&git.pull_remote, &git.push_remote) {
            (Some(pull), Some(push)) => (pull.is_some(), push.is_some()),
            // Daemons before 0.17.5 only work with origin.
            _ => {
                let can_start = is_own || matches!(git.first_push_remote, Some(Some(_)));
                let can_push = upstream != Upstream::None || can_start;
                (status.has_remote, status.has_remote && can_push)
            }
        };
        Some(Self {
            is_broken: status.error.is_some(),
            is_dirty: git.is_dirty,
            is_own_worktree: is_own,
            base: Base {
                name,
                is_current,
                takes_merges,
                ahead: counts.map_or(0, |counts| counts.ahead.0 as u64),
                behind: counts.map_or(0, |counts| counts.behind.0 as u64),
            },
            upstream,
            ahead: git.ahead_of_upstream.as_ref().map(|count| count.0 as u64),
            behind: git.behind_upstream.as_ref().map(|count| count.0 as u64),
            can_pull,
            can_push,
        })
    }
}
