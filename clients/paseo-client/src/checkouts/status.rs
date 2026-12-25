//! What Git and the forge say about a folder.

use paseo_protocol::{
    CheckoutCommitsListResponsePayload, CheckoutCommitsListResponsePayloadCommitsItem,
    CheckoutDiffGetResponsePayloadError, CheckoutPrStatus, CheckoutPrStatusResponsePayload,
    CheckoutStatusResponsePayload, CheckoutStatusResponsePayloadOption2AheadBehind,
    CheckoutStatusResponsePayloadOptionBaseRefBranch,
    CheckoutStatusResponsePayloadOptionUpstreamState, CheckoutStatusUpdatePayloadMain, ForgeWeb,
    Number, PullRequestTimelineResponsePayload, PullRequestTimelineResponsePayloadError,
    PullRequestTimelineResponsePayloadItemsItem,
};
use serde_json::Value;

use crate::questions::Failure;

pub type CheckoutError = CheckoutDiffGetResponsePayloadError;
pub type BaseBranch = CheckoutStatusResponsePayloadOptionBaseRefBranch;
pub type UpstreamState = CheckoutStatusResponsePayloadOptionUpstreamState;
pub type AheadBehind = CheckoutStatusResponsePayloadOption2AheadBehind;
pub type ActivityItem = PullRequestTimelineResponsePayloadItemsItem;
pub type ActivityError = PullRequestTimelineResponsePayloadError;

/// `None` if the daemon is too old to say, and `Some(None)` if it says that there is none.
pub type Told<T> = Option<Option<T>>;

/// How a folder is checked out.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckoutStatus {
    /// The folder, as the daemon names it.
    pub folder: String,
    /// `None` if it does not belong to a Git repository.
    pub git: Option<Git>,
    pub has_remote: bool,
    pub forge_web: Option<ForgeWeb>,
    pub error: Option<CheckoutError>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Git {
    pub root: String,
    /// The repository that a worktree belongs to.
    pub main_root: Option<String>,
    /// Paseo made this worktree.
    pub is_paseo_worktree: bool,
    pub branch: Option<String>,
    pub is_dirty: bool,
    /// What the branch started from. This is the full name, if the daemon tells it.
    pub base: Option<String>,
    pub base_branch: Told<BaseBranch>,
    /// What the changes are compared with.
    pub comparison_base: Told<String>,
    /// What a new worktree starts from, if nobody names a base.
    pub default_base: Told<String>,
    /// How far the branch is from its base.
    pub ahead_behind: Option<AheadBehind>,
    /// The full name of the branch that this one follows, and how far it is from there.
    pub upstream: Told<String>,
    pub upstream_state: Option<UpstreamState>,
    pub ahead_of_upstream: Option<Number>,
    pub behind_upstream: Option<Number>,
    pub pull_remote: Told<String>,
    pub push_remote: Told<String>,
    pub first_push_remote: Told<String>,
    /// Where the folder is below the root. Empty for the root itself.
    pub path_in_root: Told<String>,
    pub remote_url: Option<String>,
}

macro_rules! git {
    ($sent:expr, $is_paseo_worktree:literal, $main_root:expr, $base:expr) => {
        CheckoutStatus {
            folder: $sent.cwd.clone(),
            has_remote: $sent.has_remote,
            forge_web: $sent.forge_web.clone(),
            error: $sent.error.clone(),
            git: Some(Git {
                root: $sent.repo_root.clone(),
                main_root: $main_root,
                is_paseo_worktree: $is_paseo_worktree,
                branch: $sent.current_branch.clone(),
                is_dirty: $sent.is_dirty,
                // Daemons up to 0.11.2 only send a name to show.
                base: $sent.base_ref_exact.clone().unwrap_or_else(|| $base),
                base_branch: $sent.base_ref_branch.clone(),
                comparison_base: $sent.comparison_base_ref.clone(),
                default_base: $sent.default_base_ref.clone(),
                ahead_behind: $sent.ahead_behind.clone(),
                upstream: $sent.upstream_ref.clone(),
                upstream_state: $sent.upstream_state.clone(),
                ahead_of_upstream: $sent.ahead_of_origin.clone(),
                behind_upstream: $sent.behind_of_origin.clone(),
                pull_remote: $sent.pull_remote.clone(),
                push_remote: $sent.push_remote.clone(),
                first_push_remote: $sent.first_push_remote.clone(),
                path_in_root: $sent.worktree_relative_cwd.clone(),
                remote_url: $sent.remote_url.clone(),
            }),
        }
    };
}

/// The answer and the update have the same shape under different names.
macro_rules! from_wire {
    ($($wire:ident),+) => {$(
        impl From<&$wire> for CheckoutStatus {
            fn from(sent: &$wire) -> Self {
                match sent {
                    $wire::Option(sent) => Self {
                        folder: sent.cwd.clone(),
                        git: None,
                        has_remote: sent.has_remote,
                        forge_web: sent.forge_web.clone(),
                        error: sent.error.clone(),
                    },
                    $wire::Option_(sent) => {
                        git!(sent, false, sent.main_repo_root.clone().flatten(), sent.base_ref.clone())
                    }
                    $wire::Option__(sent) => {
                        git!(sent, true, Some(sent.main_repo_root.clone()), Some(sent.base_ref.clone()))
                    }
                }
            }
        }
    )+};
}

from_wire!(
    CheckoutStatusResponsePayload,
    CheckoutStatusUpdatePayloadMain
);

/// Whether the daemon can ask the forge, such as GitHub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForgeAccess {
    Authenticated,
    Unauthenticated,
    /// The forge's own command line program is missing.
    NoProgram,
    NoRemote,
    Error,
}

/// The pull request of the branch.
#[derive(Debug, Clone, PartialEq)]
pub struct PullRequestStatus {
    /// `None` if there is none.
    pub pull_request: Option<CheckoutPrStatus>,
    pub forge: Option<String>,
    pub access: ForgeAccess,
    pub has_forge_features: bool,
    pub error: Option<CheckoutError>,
}

impl From<&CheckoutPrStatusResponsePayload> for PullRequestStatus {
    fn from(sent: &CheckoutPrStatusResponsePayload) -> Self {
        let access = match sent.auth_state.as_ref().and_then(Value::as_str) {
            Some("authenticated") => ForgeAccess::Authenticated,
            Some("unauthenticated") => ForgeAccess::Unauthenticated,
            Some("cli_missing") => ForgeAccess::NoProgram,
            Some("no_remote") => ForgeAccess::NoRemote,
            Some("error") => ForgeAccess::Error,
            // Older daemons only say whether it works.
            _ if sent.github_features_enabled => ForgeAccess::Authenticated,
            _ => ForgeAccess::Unauthenticated,
        };
        Self {
            pull_request: sent.status.clone(),
            forge: sent.forge.clone(),
            access,
            has_forge_features: sent.github_features_enabled,
            error: sent.error.clone(),
        }
    }
}

/// The newest commits of the branch.
#[derive(Debug, Clone, PartialEq)]
pub struct Commits {
    pub base: Option<String>,
    pub commits: Vec<Commit>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    pub about: CheckoutCommitsListResponsePayloadCommitsItem,
    /// It belongs to the base, and not only to this branch.
    pub is_on_base: bool,
}

impl TryFrom<&CheckoutCommitsListResponsePayload> for Commits {
    type Error = Failure;

    fn try_from(sent: &CheckoutCommitsListResponsePayload) -> Result<Self, Failure> {
        if let Some(error) = &sent.error {
            return Err(refused(error));
        }
        let commits = sent.commits.iter().map(|commit| {
            Some(Commit {
                is_on_base: commit.is_on_base?,
                about: commit.clone(),
            })
        });
        Ok(Self {
            base: sent.base_ref.clone(),
            commits: commits
                .collect::<Option<_>>()
                .ok_or_else(|| Failure::Broken("checkout.commits.list.response".into()))?,
        })
    }
}

/// What people wrote about a pull request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Activity {
    /// The oldest first.
    pub items: Vec<ActivityItem>,
    /// There is more than the daemon sent.
    pub is_cut: bool,
    /// Why the forge did not tell everything.
    pub error: Option<ActivityError>,
}

impl From<&PullRequestTimelineResponsePayload> for Activity {
    fn from(sent: &PullRequestTimelineResponsePayload) -> Self {
        Self {
            items: sent.items.clone().unwrap_or_default(),
            is_cut: sent.truncated.unwrap_or_default(),
            error: sent.error.clone().flatten(),
        }
    }
}

/// The daemon answered that it could not do it. Only its text is kept, for the user to see.
pub(super) fn refused(error: &CheckoutError) -> Failure {
    Failure::Refused {
        error: error.message.clone(),
        code: None,
        request: None,
        in_answer: true,
    }
}
