//! The names of what is drawn here. They are Paseo's test IDs.

use paseo_ui::names::Name;

pub const WORKSPACE_LOADING: Name = Name::new("workspace-loading");
pub const CHAT_LOADING: Name = Name::new("agent-history-overlay");
/// Not in Paseo, where it has none.
pub const SPINNER: Name = Name::new("loading-spinner");
pub const CHAT_FAILED: Name = Name::new("agent-load-error");
pub const CHAT_RETRY: Name = Name::new("agent-load-error-retry");
