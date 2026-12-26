//! The names of what is drawn here. They are Paseo's test IDs.

use paseo_ui::names::Name;

/// Not in Paseo, where these two have none.
pub const NEW_WORKSPACE: Name = Name::new("new-workspace");
pub const NEW_WORKSPACE_IMPORT: Name = Name::new("new-workspace-import-session");
pub const NEW_AGENT_IMPORT: Name = Name::new("composer-import-agent-pill");
pub const NEW_WORKSPACE_TITLE: Name = Name::new("new-workspace-title");
pub const WORKSPACE_LOADING: Name = Name::new("workspace-loading");
pub const CHAT_LOADING: Name = Name::new("agent-history-overlay");
/// Not in Paseo, where it has none.
pub const SPINNER: Name = Name::new("loading-spinner");
pub const SUBAGENT: Name = Name::new("provider-subagent-panel");
pub const SUBAGENT_UNSUPPORTED: Name = Name::new("provider-subagent-panel-unsupported");
pub const CHAT_FAILED: Name = Name::new("agent-load-error");
pub const CHAT_RETRY: Name = Name::new("agent-load-error-retry");
pub const RECONNECTING: Name = Name::new("agent-reconnecting-toast");
pub const UPDATING: Name = Name::new("agent-updating-toast");
pub const NOT_UPDATED: Name = Name::new("agent-timeline-sync-error");
pub const UPDATE_AGAIN: Name = Name::new("agent-timeline-sync-retry");
/// Not in Paseo, where it has none.
pub const TERMINAL_DISCONNECTED: Name = Name::new("terminal-disconnected");
pub const TERMINAL_LOADING: Name = Name::new("terminal-attach-loading");
pub const FILE_UPLOADING: Name = Name::new("terminal-file-uploading");
/// Not in Paseo, whose menu is one of the system, and neither are these.
pub const TERMINAL_MENU: Name = Name::new("terminal-menu");
pub const TERMINAL_COPY: Name = Name::new("terminal-menu-copy");
pub const TERMINAL_PASTE: Name = Name::new("terminal-menu-paste");
pub const TERMINAL_SELECT_ALL: Name = Name::new("terminal-menu-select-all");
pub const TERMINAL_KEYS: Name = Name::new("terminal-virtual-keyboard");
pub const TERMINAL_PASTE_KEY: Name = Name::new("terminal-paste");
pub const TERMINAL_COPY_KEY: Name = Name::new("terminal-copy");
pub const TERMINAL_KEYBOARD: Name = Name::new("terminal-keyboard-toggle");
/// Not in Paseo, and neither are those of its parts.
pub const TERMINAL_FIND: Name = Name::new("terminal-find");
/// Not in Paseo either.
pub const TERMINAL_PROBLEM: Name = Name::new("terminal-stream-error");

pub const AGENT_ARCHIVED: Name = Name::new("agent-archived-toast");
pub const UNDO_ARCHIVE: Name = Name::new("agent-archived-toast-undo");
/// The bar in the sidebar while the user picks out several workspaces.
pub const SELECTION: Name = Name::new("workspace-selection-toast");
pub const SELECTION_COUNT: Name = Name::new("workspace-selection-count");
pub const SELECTION_ARCHIVE: Name = Name::new("workspace-selection-archive");
pub const SELECTION_EXIT: Name = Name::new("workspace-selection-exit");

/// Tells that a workspace is archived, with a button to take that back.
pub const WORKSPACE_ARCHIVED: Name = Name::new("workspace-archived-toast");
pub const UNDO_WORKSPACE_ARCHIVE: Name = Name::new("workspace-archived-toast-undo");

pub const ARCHIVED: Name = Name::new("agent-archived-callout");
pub const ARCHIVING: Name = Name::new("agent-archiving-overlay");
/// It has no name in Paseo.
pub const ARCHIVING_SPINNER: Name = Name::new("agent-archiving-spinner");
pub const UNARCHIVING: Name = Name::new("agent-unarchiving-callout");
/// These two have no names in Paseo.
pub const UNARCHIVE: Name = Name::new("agent-unarchive-button");
pub const UNARCHIVING_SPINNER: Name = Name::new("agent-unarchiving-spinner");
pub const UNARCHIVE_ERROR: Name = Name::new("agent-unarchive-error");

/// The page in place of a workspace that is not there. It has no name in Paseo, and neither have the
/// reason, the problem of a failed look and the two buttons.
pub const AWAY: Name = Name::new("workspace-away");
pub const AWAY_REASON: Name = Name::new("workspace-away-reason");
pub const UNREACHABLE: Name = Name::new("workspace-unreachable");
pub const REFUSED: Name = Name::new("workspace-unreachable-refusal");
pub const REFUSED_WHY: Name = Name::new("workspace-refusal-description");
pub const REFUSED_BY: Name = Name::new("workspace-refusal-host-message");
/// In the tab of an agent whose daemon refuses the app.
pub const AGENT_REFUSED: Name = Name::new("agent-panel-refusal-alert");
pub const AGENT_REFUSED_WHY: Name = Name::new("agent-panel-refusal-alert-description");
pub const AGENT_REFUSED_BY: Name = Name::new("agent-panel-refusal-alert-host-message");
pub const AGENT_REACH_AGAIN: Name = Name::new("agent-panel-refusal-alert-primary-action");
pub const REACH_AGAIN: Name = Name::new("workspace-refusal-primary-action");
pub const MANAGE_HOST: Name = Name::new("workspace-manage-host");
/// The page for an agent that a link leads to, until its daemon has told where it works.
pub const AGENT_LOOKED_UP: Name = Name::new("agent-route-fetching");
pub const AGENT_FAILED: Name = Name::new("agent-route-lookup-error");
pub const AGENT_WAITS: Name = Name::new("agent-route-waiting-for-host");
pub const AWAY_BACK: Name = Name::new("workspace-away-back");
pub const AWAY_RETRY: Name = Name::new("workspace-away-retry");
pub const AWAY_NAME: Name = Name::new("workspace-archived-name");
pub const AWAY_TIME: Name = Name::new("workspace-archived-time");
pub const AWAY_BRANCH: Name = Name::new("workspace-archived-branch");
pub const AWAY_PROBLEM: Name = Name::new("workspace-recovery-error");
pub const UNARCHIVE_WORKSPACE: Name = Name::new("workspace-recovery-action");

/// Of a key below a terminal, such as `esc`.
pub fn terminal_key(id: &str) -> Name {
    Name::of("terminal-key", id)
}

/// Not in Paseo, where it has none.
pub const FOLDER_MISSING: Name = Name::new("workspace-directory-missing");

pub fn rename_agent(id: &str) -> Name {
    Name::of("workspace-tab-rename-modal-agent", id)
}
pub fn rename_terminal(id: &str) -> Name {
    Name::of("workspace-tab-rename-modal-terminal", id)
}
pub const PROFILE_SAVED: Name = Name::new("model-profile-created-toast");
pub const PROFILE_EDIT: Name = Name::new("model-profile-created-edit");
pub const PROFILE_UNDO: Name = Name::new("model-profile-created-undo");

/// Over the footer of the sidebar, while this project has no setup for worktrees.
pub fn setup_notice(project: &str) -> Name {
    Name::of("worktree-setup-callout", project)
}
