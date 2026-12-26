//! What the page for a new workspace needs of a daemon.

use gpui::{App, Task};
use paseo_client::Failure;
use paseo_client::checkouts::Git;
use paseo_client::checkouts::branches::BranchDetail;
use paseo_client::creation::NewWorkspace;
use paseo_client::references::Found;
use paseo_protocol::{CheckoutWorktree, CreationSnapshotWorkspace};
use paseo_ui::host_badge::HostBadge;
use paseo_ui::icon::Icon;

use crate::daemon::{Answer, Hear};

pub trait Workspaces {
    /// Makes a workspace, perhaps with its first agent, whose ID it tells. `ready` gets the
    /// workspace as soon as it is there, which can be long before the agent is.
    fn make_workspace(
        &self,
        new: NewWorkspace,
        ready: Hear<CreationSnapshotWorkspace>,
        cx: &mut App,
    ) -> Task<Result<Option<String>, Failure>>;
    /// Tells how a folder is checked out, now and after each change, until the task is dropped.
    /// `None` without Git.
    fn follow_git(&self, folder: &str, hear: Hear<Option<Git>>, cx: &mut App) -> Task<()>;
    /// The branches in the repository of a folder that fit a text.
    fn list_branches(&self, folder: &str, text: &str) -> Answer<Vec<BranchDetail>>;
    /// The change requests there that fit a text.
    fn search_changes(&self, folder: &str, text: &str) -> Answer<Vec<Found>>;
    /// All worktrees of the repository, whoever made them.
    fn list_worktrees(&self, folder: &str) -> Answer<Vec<CheckoutWorktree>>;
}

/// By what the user tells a daemon from others.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Machine {
    pub label: String,
    pub icon: Option<Icon>,
    /// Where it is, such as `127.0.0.1:6869`.
    pub address: Option<String>,
    /// How its workspaces tell that they are there. `None` if they do not.
    pub badge: Option<HostBadge>,
}
