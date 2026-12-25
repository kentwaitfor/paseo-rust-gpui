//! The number on the app's icon, and the icon of the browser's tab.

use std::num::NonZeroUsize;

use paseo_protocol::{
    AgentSnapshotPayload, AgentStatus, CreationSnapshotWorkspaceStatus as WorkspaceStatus,
};

/// An agent or the state of a workspace, and whether that workspace is one in the background.
#[derive(Debug, Clone, Copy)]
pub struct Listed<T> {
    pub what: T,
    pub is_in_background: bool,
}

impl<T> Listed<T> {
    /// The sidebar hides the workspaces in the background, unless the person wants to see them.
    const fn is_shown(&self, shows_background: bool) -> bool {
        shows_background || !self.is_in_background
    }
}

/// How many workspaces of all daemons wait for the person.
pub fn waiting(
    workspaces: impl IntoIterator<Item = Listed<WorkspaceStatus>>,
    shows_background: bool,
) -> Option<NonZeroUsize> {
    let waits = |workspace: &Listed<WorkspaceStatus>| {
        let waits = match workspace.what {
            WorkspaceStatus::NeedsInput | WorkspaceStatus::Failed | WorkspaceStatus::Attention => {
                true
            }
            WorkspaceStatus::Running | WorkspaceStatus::Waiting | WorkspaceStatus::Done => false,
        };
        waits && workspace.is_shown(shows_background)
    };
    NonZeroUsize::new(workspaces.into_iter().filter(waits).count())
}

/// What the icon of the browser's tab says about the agents of all daemons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabSign {
    Nothing,
    Running,
    Attention,
}

impl TabSign {
    pub fn of<'a>(
        agents: impl IntoIterator<Item = Listed<&'a AgentSnapshotPayload>>,
        shows_background: bool,
    ) -> Self {
        let mut sign = Self::Nothing;
        for agent in agents {
            let said = agent.what;
            let is_archived = said.archived_at.as_ref().is_some_and(Option::is_some);
            let is_hidden = said.background == Some(true) || is_archived;
            if is_hidden || !agent.is_shown(shows_background) {
                continue;
            }
            if said.status == AgentStatus::Running {
                return Self::Running;
            }
            if said.requires_attention == Some(true) || !said.pending_permissions.is_empty() {
                sign = Self::Attention;
            }
        }
        sign
    }

    /// The name of its picture in Paseo's app. The colors are for the system, not for the app's theme.
    pub const fn picture(self, is_dark: bool) -> &'static str {
        match (self, is_dark) {
            (Self::Nothing, true) => "favicon-dark.png",
            (Self::Running, true) => "favicon-dark-running.png",
            (Self::Attention, true) => "favicon-dark-attention.png",
            (Self::Nothing, false) => "favicon-light.png",
            (Self::Running, false) => "favicon-light-running.png",
            (Self::Attention, false) => "favicon-light-attention.png",
        }
    }
}
