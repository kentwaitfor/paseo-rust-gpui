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

/// Tells that a workspace is archived, with a button to take that back.
pub const ARCHIVED: Name = Name::new("workspace-archived-toast");
pub const UNDO_ARCHIVE: Name = Name::new("workspace-archived-toast-undo");
