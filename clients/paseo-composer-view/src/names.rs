//! The names of what is drawn here. They are Paseo's test IDs, where it has one.

use paseo_ui::names::Name;

pub const BOX: Name = Name::new("message-input-root");
/// The attachments, above the text.
pub const TRAY: Name = Name::new("composer-attachment-tray");
pub const ATTACH: Name = Name::new("message-input-attach-button");
pub const ATTACH_MENU: Name = Name::new("message-input-attachment-menu");
pub const ADD_PICTURE: Name = Name::new("message-input-attachment-menu-item-image");
pub const PASTE_PICTURE: Name = Name::new("message-input-attachment-menu-item-paste-image");
pub const ADD_FILE: Name = Name::new("message-input-attachment-menu-item-file");
pub const METER: Name = Name::new("context-window-meter");
pub const METER_DETAILS: Name = Name::new("context-window-details");
pub const ERROR: Name = Name::new("composer-error");
pub const SWITCH: Name = Name::new("staged-provider-switch-banner");
pub const SWITCH_CANCEL: Name = Name::new("cancel-staged-provider-switch");
pub const CONTROLS: Name = Name::new("agent-controls-toolbar");
pub const MODEL: Name = Name::new("combined-model-selector");
pub const THINKING: Name = Name::new("agent-thinking-selector");
pub const MODE: Name = Name::new("mode-control");
pub const OPTIONS: Name = Name::new("agent-controls-features");
pub const MODEL_LIST: Name = Name::new("model-picker");
pub const MODEL_SEARCH: Name = Name::new("model-search-input");
pub const MODEL_RAIL: Name = Name::new("model-picker-rail");
pub const MODEL_ROWS: Name = Name::new("model-picker-model-list");
pub const NO_MODELS_FOUND: Name = Name::new("model-search-empty");

// Not in Paseo, where they have no names.
pub const MODEL_BOX: Name = Name::new("model-picker-box");
pub const MODELS_LOADING: Name = Name::new("model-picker-spinner");
pub const MODELS_RETRY: Name = Name::new("model-picker-retry");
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

/// A provider in the rail of the list of models.
pub fn provider(id: &str) -> Name {
    Name::of("model-provider", id)
}

pub fn model(provider: &str, id: &str) -> Name {
    Name::of("model-row", format!("{provider}-{id}"))
}

pub fn model_fold(provider: &str) -> Name {
    Name::of("model-fold", provider)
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
