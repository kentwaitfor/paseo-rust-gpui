//! The names of what is drawn here. They are Paseo's test IDs, where it has one.

use paseo_ui::names::Name;

pub const BOX: Name = Name::new("message-input-root");
pub const METER: Name = Name::new("context-window-meter");
pub const METER_DETAILS: Name = Name::new("context-window-details");
pub const ERROR: Name = Name::new("composer-error");
pub const CONTROLS: Name = Name::new("agent-controls-toolbar");
pub const MODEL: Name = Name::new("combined-model-selector");
pub const THINKING: Name = Name::new("agent-thinking-selector");
pub const MODE: Name = Name::new("mode-control");
pub const OPTIONS: Name = Name::new("agent-controls-features");

// Not in Paseo, where they have no names.
/// The list of issues and pull requests.
pub const REFERENCES: Name = Name::new("composer-reference-list");
pub const TEXT: Name = Name::new("message-input-text");
pub const FOCUS_HINT: Name = Name::new("message-input-focus-hint");
pub const SEND: Name = Name::new("message-input-send");
pub const STOP: Name = Name::new("message-input-stop");
pub const SPINNER: Name = Name::new("message-input-spinner");
pub const LEVELS: Name = Name::new("agent-thinking-list");
pub const MODES: Name = Name::new("mode-list");
pub const OPTION_CHOICES: Name = Name::new("agent-feature-list");
pub const QUEUE: Name = Name::new("composer-queue");
pub const QUEUE_RETRY: Name = Name::new("composer-queue-retry");

pub fn option(key: &str) -> Name {
    Name::of("agent-feature", key)
}

pub fn waiting(id: &str) -> Name {
    Name::of("composer-queue-row", id)
}

pub fn edit(id: &str) -> Name {
    Name::of("composer-queue-edit", id)
}

pub fn send_now(id: &str) -> Name {
    Name::of("composer-queue-send-now", id)
}

pub fn cancel(id: &str) -> Name {
    Name::of("composer-queue-cancel", id)
}
