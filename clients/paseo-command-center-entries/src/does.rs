use paseo_client::directory::Choice;
use paseo_protocol::AgentRewindMode;
use paseo_settings::ThemeChoice;
use paseo_shortcuts::Action;
use paseo_workspaces::{Assignment, Grouping};

/// What choosing an entry does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    /// Of a value that is chosen already.
    Nothing,
    /// The same as its keys, on what is below the command center.
    Shortcut(Action),
    /// Unlike with its keys, the switcher stays open until something is chosen.
    SwitchWorkspace,
    ImportSession,
    ShowHome,
    ShowSchedules,
    /// Its keys would also leave them.
    ShowSettings,
    Theme(ThemeChoice),
    GroupBy(Grouping),
    Git(paseo_git_actions::Action),
    /// Only of a workspace without Git. One with it has [`Self::Git`] for this.
    ArchiveWorkspace,
    RenameWorkspace,
    /// Gives the workspace a label, or takes it away.
    Label(Assignment),
    CopyPath,
    CopyBranch,
    ShowSetup,
    OpenPanel(Panel, Place),
    /// With the tab that is open.
    Tab(TabDo),
    Model {
        provider: String,
        model: String,
    },
    /// Anything else about the agent.
    Agent(Choice),
    /// Goes back to before the last message.
    Rewind(AgentRewindMode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Changes,
    Files,
    ChangeRequest,
}

/// Where a panel opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Where the user has such panels.
    Usual,
    SidePane,
    FocusedPane,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabDo {
    Rename,
    /// Of an agent or a terminal.
    CopyId,
    /// Starts the agent again.
    Reload,
    CopyResumeCommand,
    /// Of a file.
    CopyPath,
    RevealInFiles,
    CloseLeft,
    CloseRight,
    CloseOthers,
}

impl Do {
    /// The shortcut whose keys are written beside it.
    pub(crate) const fn shortcut(&self) -> Option<Action> {
        match self {
            Self::Shortcut(action) => Some(*action),
            Self::SwitchWorkspace => Some(Action::SwitchWorkspace),
            Self::ShowSettings => Some(Action::ToggleSettings),
            Self::Git(paseo_git_actions::Action::Archive) | Self::ArchiveWorkspace => {
                Some(Action::ArchiveWorkspace)
            }
            _ => None,
        }
    }
}
