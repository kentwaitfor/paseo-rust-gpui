//! The names of what is drawn here. They are Paseo's test IDs.

use paseo_ui::names::Name;

pub const WORKSPACE_LOADING: Name = Name::new("workspace-loading");
pub const CHAT_LOADING: Name = Name::new("agent-history-overlay");
/// Not in Paseo, where it has none.
pub const SPINNER: Name = Name::new("loading-spinner");
pub const CHAT_FAILED: Name = Name::new("agent-load-error");
pub const CHAT_RETRY: Name = Name::new("agent-load-error-retry");
/// Not in Paseo, where it has none.
pub const TERMINAL_DISCONNECTED: Name = Name::new("terminal-disconnected");
pub const TERMINAL_LOADING: Name = Name::new("terminal-attach-loading");
/// Not in Paseo either.
pub const TERMINAL_PROBLEM: Name = Name::new("terminal-stream-error");

/// The bar in the sidebar while the user picks out several workspaces.
pub const SELECTION: Name = Name::new("workspace-selection-toast");
pub const SELECTION_COUNT: Name = Name::new("workspace-selection-count");
pub const SELECTION_ARCHIVE: Name = Name::new("workspace-selection-archive");
pub const SELECTION_EXIT: Name = Name::new("workspace-selection-exit");

/// Tells that a workspace is archived, with a button to take that back.
pub const ARCHIVED: Name = Name::new("workspace-archived-toast");
pub const UNDO_ARCHIVE: Name = Name::new("workspace-archived-toast-undo");
