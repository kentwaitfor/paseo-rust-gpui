//! What Git says about the folder of a workspace.

use paseo_protocol::{
    CheckoutStatusResponsePayload as Answered,
    CheckoutStatusResponsePayloadOptionBaseRefBranch as BaseBranch,
    CheckoutStatusResponsePayloadOptionUpstreamState as State,
    CheckoutStatusUpdatePayloadMain as Pushed,
};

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

macro_rules! repository {
    ($status:expr, $is_own:literal, $base:expr) => {{
        let status = $status;
        // Older daemons only tell the name to show.
        let name = status.base_ref_exact.clone().unwrap_or($base);
        let current = status.current_branch.as_deref();
        let told = status.base_ref_branch.as_ref();
        let (is_current, takes_merges) = relation(current, name.as_deref(), told);
        let counts = status.ahead_behind.as_ref();
        let upstream = match status.upstream_state {
            Some(State::Tracked) => Upstream::Tracked,
            Some(State::None) => Upstream::None,
            Some(State::Gone) => Upstream::Gone,
            Some(State::Unknown) => Upstream::Unknown,
            // Daemons before 0.17.4 tell the same for a branch that was never pushed and for one
            // that was deleted. Of a worktree of Paseo the first is known.
            None if status.ahead_of_origin.is_some() => Upstream::Tracked,
            None if $is_own => Upstream::None,
            None => Upstream::Unknown,
        };
        let (can_pull, can_push) = match (&status.pull_remote, &status.push_remote) {
            (Some(pull), Some(push)) => (pull.is_some(), push.is_some()),
            // Daemons before 0.17.5 only work with origin.
            _ => {
                let can_start = $is_own || matches!(status.first_push_remote, Some(Some(_)));
                let has_remote = status.has_remote;
                (
                    has_remote,
                    has_remote && (upstream != Upstream::None || can_start),
                )
            }
        };
        Some(Self {
            is_broken: status.error.is_some(),
            is_dirty: status.is_dirty,
            is_own_worktree: $is_own,
            base: Base {
                name,
                is_current,
                takes_merges,
                ahead: counts.map_or(0, |counts| counts.ahead.0 as u64),
                behind: counts.map_or(0, |counts| counts.behind.0 as u64),
            },
            upstream,
            ahead: status.ahead_of_origin.as_ref().map(|count| count.0 as u64),
            behind: status.behind_of_origin.as_ref().map(|count| count.0 as u64),
            can_pull,
            can_push,
        })
    }};
}

impl Repository {
    /// None if the folder is in no repository.
    pub fn answered(payload: &Answered) -> Option<Self> {
        match payload {
            Answered::Option(_) => None,
            Answered::Option_(status) => repository!(status, false, status.base_ref.clone()),
            Answered::Option__(status) => repository!(status, true, Some(status.base_ref.clone())),
        }
    }

    pub fn pushed(payload: &Pushed) -> Option<Self> {
        match payload {
            Pushed::Option(_) => None,
            Pushed::Option_(status) => repository!(status, false, status.base_ref.clone()),
            Pushed::Option__(status) => repository!(status, true, Some(status.base_ref.clone())),
        }
    }
}
