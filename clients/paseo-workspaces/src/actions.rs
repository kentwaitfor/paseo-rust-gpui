//! What the user can do with a workspace from the list.

use crate::state::State;
use crate::workspace::Workspace;

/// What a daemon can do with its workspaces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Abilities {
    pub pins: bool,
    pub marks_unread: bool,
    /// It tells before what would be lost, and can take it back.
    pub archives: bool,
    /// It tells before what would be lost with a workspace.
    pub tells_losses: bool,
    pub removes_projects: bool,
    /// It is on this machine, which can show its folders.
    pub opens_folders: bool,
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
    /// Shows its folder in the program of the system for that.
    OpenFolder,
    /// Begins to pick out several of them.
    Select,
    Archive,
}

impl Workspace {
    pub fn can_archive(&self) -> bool {
        self.can.archives && !self.is_archiving
    }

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
            self.near_folder.as_ref().map(|_| Action::OpenFolder),
            // They can only be archived together.
            self.can.archives.then_some(Action::Select),
            self.can_archive().then_some(Action::Archive),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
