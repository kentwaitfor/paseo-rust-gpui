//! Which setups the user has to look at.

use std::collections::BTreeSet;

use crate::key::{HostId, WorkspaceKey};
use crate::worktree_setup::Status;

/// A setup that failed or is blocked opens its tab once, when the user is in its workspace. After
/// that the tab stays closed if the user closes it, until the setup goes well and fails again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FailedSetups(BTreeSet<WorkspaceKey>);

const fn needs_a_look(status: Option<Status>) -> bool {
    matches!(status, Some(Status::Failed | Status::Blocked))
}

impl FailedSetups {
    /// What a daemon says of a workspace, whether the user is there or not.
    pub fn follow(&mut self, workspace: &WorkspaceKey, status: Option<Status>) {
        if !needs_a_look(status) {
            self.0.remove(workspace);
        }
    }

    /// Whether the tab opens now. The user is in this workspace.
    pub fn opens(&mut self, workspace: &WorkspaceKey, status: Option<Status>) -> bool {
        needs_a_look(status) && self.0.insert(workspace.clone())
    }

    /// The workspace is gone.
    pub fn forget(&mut self, workspace: &WorkspaceKey) {
        self.0.remove(workspace);
    }

    /// The user removed this host.
    pub fn forget_host(&mut self, host: &HostId) {
        self.0.retain(|workspace| workspace.host != *host);
    }
}

/// Whether the workspace offers to show its setup. A daemon that is too old for that does not say
/// whether there is one, so the panel tells the user.
pub const fn can_show_setup(status: Option<Status>, is_observed: bool) -> bool {
    !is_observed || status.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: &str) -> WorkspaceKey {
        WorkspaceKey {
            host: HostId("host".into()),
            id: id.into(),
        }
    }

    #[test]
    fn a_setup_that_failed_opens_once() {
        let (mut setups, here) = (FailedSetups::default(), key("here"));
        let mut opens = |status| {
            setups.follow(&here, status);
            setups.opens(&here, status)
        };
        assert!(!opens(None));
        assert!(!opens(Some(Status::Running)));
        assert!(opens(Some(Status::Failed)));
        assert!(!opens(Some(Status::Failed)));
        assert!(!opens(Some(Status::Blocked)));
        assert!(!opens(Some(Status::Running)));
        assert!(opens(Some(Status::Blocked)));
    }

    #[test]
    fn each_workspace_counts_by_itself() {
        let mut setups = FailedSetups::default();
        let failed = Some(Status::Failed);
        assert!(setups.opens(&key("one"), failed));
        assert!(setups.opens(&key("two"), failed));
        setups.forget(&key("one"));
        assert!(setups.opens(&key("one"), failed));
        assert!(!setups.opens(&key("two"), failed));
        setups.forget_host(&HostId("host".into()));
        assert!(setups.opens(&key("two"), failed));
    }

    #[test]
    fn a_setup_can_be_shown_if_there_is_one_or_nobody_knows() {
        assert!(!can_show_setup(None, true));
        assert!(can_show_setup(Some(Status::Completed), true));
        assert!(can_show_setup(None, false));
    }
}
