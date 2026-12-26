//! The names of what is drawn here. They are Paseo's test IDs, where it has one.

use paseo_ui::names::Name;

pub const BOX: Name = Name::new("message-input-root");
/// The attachments, above the text.
pub const TRAY: Name = Name::new("composer-attachment-tray");
pub const ATTACH: Name = Name::new("message-input-attach-button");
pub const ATTACH_MENU: Name = Name::new("message-input-attachment-menu");
pub const ADD_PICTURE: Name = Name::new("message-input-attachment-menu-item-image");
pub const PASTE_PICTURE: Name = Name::new("message-input-attachment-menu-item-paste-image");
pub const ADD_REFERENCE: Name = Name::new("message-input-attachment-menu-item-github");
pub const ADD_FILE: Name = Name::new("message-input-attachment-menu-item-file");
pub const METER: Name = Name::new("context-window-meter");
pub const METER_DETAILS: Name = Name::new("context-window-details");
/// The box while it fills the area that it is in.
pub const LARGE: Name = Name::new("composer-fullscreen");
pub const ERROR: Name = Name::new("composer-error");
pub const CHOOSE_AGAIN: Name = Name::new("retry-failed-startup-settings");
pub const LEAVE_CHOICE: Name = Name::new("dismiss-failed-startup-settings");
/// Instead of the button that sends, for a new workspace.
pub const CREATE: Name = Name::new("workspace-create-submit");
/// Starts a terminal in a new workspace.
pub const LAUNCH: Name = Name::new("new-workspace-launch-submit");
/// A command in place of the text.
pub const FIXED: Name = Name::new("composer-readonly-content");
pub const SWITCH: Name = Name::new("staged-provider-switch-banner");
pub const SWITCH_CANCEL: Name = Name::new("cancel-staged-provider-switch");
pub const CONTROLS: Name = Name::new("agent-controls-toolbar");
pub const MODEL: Name = Name::new("combined-model-selector");
pub const THINKING: Name = Name::new("agent-thinking-selector");
pub const MODE: Name = Name::new("mode-control");
pub const OPTIONS: Name = Name::new("agent-controls-features");
/// The sheet of a form, with nothing but models.
pub const MODEL_SHEET: Name = Name::new("model-selector-sheet");
pub const MODEL_LIST: Name = Name::new("model-picker");
pub const MODEL_SEARCH: Name = Name::new("model-search-input");
pub const MODEL_RAIL: Name = Name::new("model-picker-rail");
pub const MODEL_ROWS: Name = Name::new("model-picker-model-list");
pub const RAIL_PROFILES: Name = Name::new("model-picker-rail-profiles");
pub const EDIT_PROFILES: Name = Name::new("model-profiles-edit");

/// Opens the settings of a provider.
pub fn provider_settings(id: &str) -> Name {
    Name::of("selector-header-settings", id)
}
pub const CREATE_PROFILE: Name = Name::new("model-profiles-empty");
pub const PROFILES_CARD: Name = Name::new("agent-controls-profiles-card");
pub const PROFILES_HEADER: Name = Name::new("agent-controls-profiles");
pub const PROFILES_LIST: Name = Name::new("agent-controls-profiles-list");
pub const NO_MODELS_FOUND: Name = Name::new("model-search-empty");
pub const SHEET: Name = Name::new("agent-controls-model-sheet");
pub const GATHERED: Name = Name::new("agent-features-sheet");
pub const SHEET_HOME: Name = Name::new("agent-controls-settings-list");
pub const SHEET_MODEL: Name = Name::new("agent-controls-model");
pub const SHEET_THINKING: Name = Name::new("agent-controls-thinking");
pub const MODE_CARD: Name = MODE;
pub const PICKS: Name = Name::new("agent-controls-select-page");
pub const PICKS_SEARCH: Name = Name::new("agent-controls-select-search");
pub const STACK: Name = Name::new("mobile-model-page");
pub const STACK_ROWS: Name = Name::new("compact-model-list");
pub const STACK_SEARCH: Name = Name::new("model-search-all-input");
pub const FOUND: Name = Name::new("mobile-model-search-results");
pub const NO_PROVIDERS: Name = Name::new("model-browser-no-providers");

// Not in Paseo, where they have no names.
/// The list of issues and pull requests.
pub const REFERENCES: Name = Name::new("composer-reference-list");
pub const MODEL_BOX: Name = Name::new("model-picker-box");
pub const MODELS_LOADING: Name = Name::new("model-picker-spinner");
pub const MODELS_RETRY: Name = Name::new("model-picker-retry");
pub const ENLARGE: Name = Name::new("composer-enlarge");
pub const SHRINK: Name = Name::new("composer-shrink");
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

/// The list of commands or files.
pub const COMPLETION: Name = Name::new("composer-autocomplete-popover");
pub const COMPLETION_LOADING: Name = Name::new("composer-autocomplete-loading");
pub const COMPLETION_ERROR: Name = Name::new("composer-autocomplete-error");
// Not in Paseo, where they have no names.
pub const COMPLETION_SPINNER: Name = Name::new("composer-autocomplete-spinner");
pub const COMPLETION_RETRY: Name = Name::new("composer-autocomplete-retry");

/// An entry of that list, by what it says. It has no name in Paseo.
pub fn completion(label: &str) -> Name {
    Name::of("composer-autocomplete-row", label)
}

pub fn option(key: &str) -> Name {
    Name::of("agent-feature", key)
}

/// A provider in the rail of the list of models.
pub fn provider(id: &str) -> Name {
    Name::of("model-provider", id)
}

/// The one whose models are to see in the sheet.
pub fn open_provider(id: &str) -> Name {
    Name::of("model-provider-section", id)
}

pub fn mode(id: &str) -> Name {
    Name::of("mode-option", id)
}

pub fn model(provider: &str, id: &str) -> Name {
    Name::of("model-row", format!("{provider}-{id}"))
}

pub fn model_fold(provider: &str) -> Name {
    Name::of("model-fold", provider)
}

pub fn profile(id: &str) -> Name {
    Name::of("model-profile-row", id)
}

/// A button of a model for its profiles.
pub fn model_profile(kind: &str, provider: &str, id: &str) -> Name {
    Name::of(kind, format!("{provider}-{id}"))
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
