//! What stands beside the panes of a workspace: a pane of its own for the files, the changes and
//! whatever else the user puts there. How its tabs are kept is in `paned_tabs`.

use crate::launching::Dock;
use crate::tabs::Subject;

/// What a tab shows of the workspace itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExplorerView {
    Files,
    /// As a tree. The text of the changes has a tab of its own.
    Changes,
    /// What the pull request of the branch says.
    PullRequest,
}

impl ExplorerView {
    /// What Paseo calls it.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Changes => "changes_tree",
            Self::PullRequest => "pull_request",
        }
    }

    pub(crate) fn of(kind: &str) -> Option<Self> {
        let all = [Self::Files, Self::Changes, Self::PullRequest];
        all.into_iter().find(|view| view.kind() == kind)
    }

    /// A tree is only in the explorer, and always one of its kind.
    pub const fn is_tree(self) -> bool {
        matches!(self, Self::Files | Self::Changes)
    }
}

impl Subject {
    pub const FILES: Self = Self::View(ExplorerView::Files);
    pub const CHANGES_TREE: Self = Self::View(ExplorerView::Changes);
    pub const PULL_REQUEST: Self = Self::View(ExplorerView::PullRequest);

    /// Whether its tab can be there.
    pub const fn fits(&self, dock: Dock) -> bool {
        match (self, dock) {
            (Self::View(view), Dock::Main) => !view.is_tree(),
            (Self::Setup(_) | Self::Browser(_), Dock::Explorer) => false,
            _ => true,
        }
    }

    /// Whether its tab has a cross. The user can still close one without it from its menu.
    pub const fn has_cross(&self) -> bool {
        !matches!(self, Self::View(view) if view.is_tree())
    }
}

/// Where the pull request gets its tab. The user chooses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpensRequest {
    #[default]
    Explorer,
    Main,
    Side,
}

/// How the user left the explorer of a workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct Explorer {
    /// Whether it shows in a wide window. In a narrow one it always starts closed.
    pub is_open: bool,
    pub width: f32,
    /// The pull request got its tab once. If the user closes it, it does not come back by itself.
    pub had_request: bool,
}

impl Explorer {
    /// Until the user drags its edge.
    pub const WIDTH: f32 = 320.;
}

impl Default for Explorer {
    fn default() -> Self {
        Self {
            is_open: false,
            width: Self::WIDTH,
            had_request: false,
        }
    }
}
