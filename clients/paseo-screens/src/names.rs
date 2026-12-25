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

/// Of a key below a terminal, such as `esc`.
pub fn terminal_key(id: &str) -> Name {
    Name::of("terminal-key", id)
}

pub fn rename_terminal(id: &str) -> Name {
    Name::of("workspace-tab-rename-modal-terminal", id)
}
