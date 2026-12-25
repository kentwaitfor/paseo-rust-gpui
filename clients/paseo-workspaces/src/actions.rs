//! What the user can do with a workspace from the list.

use crate::state::State;
use crate::workspace::Workspace;

/// What a daemon can do with its workspaces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Abilities {
    pub pins: bool,
    pub marks_unread: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    CopyPath,
    CopyBranch,
    Rename,
    MarkRead,
    MarkUnread,
    Pin,
    Unpin,
}

impl Workspace {
    /// In the order of the menu.
    pub fn actions(&self) -> Vec<Action> {
        let is_news = matches!(self.state, State::Attention | State::Failed);
        let pin = match self.pinned {
            Some(_) => Action::Unpin,
            None => Action::Pin,
        };
        [
            Some(Action::CopyPath),
            self.branch.as_ref().map(|_| Action::CopyBranch),
            Some(Action::Rename),
            is_news.then_some(Action::MarkRead),
            (self.can.marks_unread && self.state == State::Done).then_some(Action::MarkUnread),
            self.can.pins.then_some(pin),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
