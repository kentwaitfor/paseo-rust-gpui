//! What keys do with the panes of a workspace.

use paseo_shortcuts::Action;
use paseo_workspaces::Side;

/// It always means the pane with the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKey {
    /// Puts a new pane beside it.
    Split(Side),
    /// Goes to the one beside it.
    Focus(Side),
    /// Takes its tab to the one beside it.
    MoveTab(Side),
    Close,
}

impl PaneKey {
    /// `None` if the action has nothing to do with panes.
    pub const fn of(action: Action) -> Option<Self> {
        Some(match action {
            Action::SplitRight => Self::Split(Side::Right),
            Action::SplitDown => Self::Split(Side::Below),
            Action::FocusLeft => Self::Focus(Side::Left),
            Action::FocusRight => Self::Focus(Side::Right),
            Action::FocusUp => Self::Focus(Side::Above),
            Action::FocusDown => Self::Focus(Side::Below),
            Action::MoveTabLeft => Self::MoveTab(Side::Left),
            Action::MoveTabRight => Self::MoveTab(Side::Right),
            Action::MoveTabUp => Self::MoveTab(Side::Above),
            Action::MoveTabDown => Self::MoveTab(Side::Below),
            Action::ClosePane => Self::Close,
            _ => return None,
        })
    }
}
