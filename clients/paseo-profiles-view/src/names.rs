//! The names of the elements, which are Paseo's test IDs.

use paseo_ui::names::Name;

pub const PAGE: Name = Name::new("agent-profiles-page");
pub const SECTION: Name = Name::new("agent-profiles-section");
pub const CARD: Name = Name::new("agent-profiles-card");
pub const DESCRIPTION: Name = Name::new("agent-profiles-description");
pub const TITLE: Name = Name::new("settings-detail-header-title");
pub const SCROLL: Name = Name::new("settings-detail-scroll-body");
pub const SEARCH: Name = Name::new("agent-profiles-search-input");
pub const SEARCH_CLEAR: Name = Name::new("agent-profiles-search-clear");
pub const ADD: Name = Name::new("agent-profiles-add-button");
pub const ADD_ROW: Name = Name::new("agent-profiles-add-row");
pub const EMPTY: Name = Name::new("agent-profiles-empty");
pub const EMPTY_ADD: Name = Name::new("agent-profiles-empty-add-button");
pub const NO_MATCHES: Name = Name::new("agent-profiles-no-matches");
pub const UNAVAILABLE: Name = Name::new("agent-profiles-unavailable");

pub const DRAWER: Name = Name::new("agent-profile-drawer");
pub const DRAWER_TITLE: Name = Name::new("agent-profile-drawer-title");
pub const PREVIOUS: Name = Name::new("agent-profile-drawer-prev");
pub const NEXT: Name = Name::new("agent-profile-drawer-next");
pub const MORE: Name = Name::new("agent-profile-drawer-more");
pub const DRAWER_DUPLICATE: Name = Name::new("agent-profile-drawer-duplicate");
pub const DRAWER_REMOVE: Name = Name::new("agent-profile-drawer-remove");
pub const CLOSE: Name = Name::new("agent-profile-drawer-close");
pub const CANCEL: Name = Name::new("agent-profile-cancel-button");
pub const SAVE: Name = Name::new("agent-profile-save-button");
pub const SHEET: Name = Name::new("agent-profile-edit-modal");
pub const SHEET_REMOVE: Name = Name::new("agent-profile-modal-remove-button");

pub const MODEL_FIELD: Name = Name::new("agent-profile-model-field");
pub const MODEL: Name = Name::new("agent-profile-model-trigger");
pub const NAME_FIELD: Name = Name::new("agent-profile-name-field");
pub const NAME: Name = Name::new("agent-profile-name-input");
pub const LOOK: Name = Name::new("agent-profile-icon-trigger");
pub const LOOK_PICKER: Name = Name::new("agent-profile-appearance-picker");
pub const CUSTOMIZE: Name = Name::new("agent-profile-customize");
pub const CUSTOMIZE_TOGGLE: Name = Name::new("agent-profile-customize-toggle");
pub const MODE_FIELD: Name = Name::new("agent-profile-mode-field");
pub const MODE: Name = Name::new("agent-profile-mode-trigger");
pub const MODE_HINT: Name = Name::new("agent-profile-mode-field-hint");
pub const THINKING_FIELD: Name = Name::new("agent-profile-thinking-field");
pub const THINKING: Name = Name::new("agent-profile-thinking-trigger");
pub const THINKING_HINT: Name = Name::new("agent-profile-thinking-field-hint");
pub const PROMPT_FIELD: Name = Name::new("agent-profile-system-prompt-field");
pub const PROMPT: Name = Name::new("agent-profile-system-prompt-input");
pub const PROMPT_HINT: Name = Name::new("agent-profile-system-prompt-field-hint");
pub const NOTES_FIELD: Name = Name::new("agent-profile-notes-field");
pub const NOTES: Name = Name::new("agent-profile-notes-input");
pub const NOTES_HINT: Name = Name::new("agent-profile-notes-field-hint");
pub const OPTIONS_FIELD: Name = Name::new("agent-profile-features-field");
pub const OPTIONS: Name = Name::new("agent-profile-features-card");
pub const PROBLEM: Name = Name::new("agent-profile-submit-error");

// Not in Paseo, where they have no names.
pub const DRAWER_BACKDROP: Name = Name::new("agent-profile-drawer-backdrop");
pub const DRAWER_MENU: Name = Name::new("agent-profile-drawer-menu");
pub const ROW_MENU: Name = Name::new("agent-profile-row-menu");
pub const MODES: Name = Name::new("agent-profile-mode-list");
pub const LEVELS: Name = Name::new("agent-profile-thinking-list");
pub const LOOK_POPOVER: Name = Name::new("agent-profile-appearance");
pub const WAITING: Name = Name::new("agent-profile-features-spinner");

pub fn row(id: &str) -> Name {
    Name::of("agent-profile-row", id)
}

pub fn press(id: &str) -> Name {
    Name::of("agent-profile-row-press", id)
}

pub fn menu(id: &str) -> Name {
    Name::of("agent-profile-menu", id)
}

pub fn notes(id: &str) -> Name {
    Name::of("agent-profile-notes", id)
}

pub fn grip(id: &str) -> Name {
    Name::of("agent-profile-drag", id)
}

/// An entry in the menu of a row: `edit`, `duplicate`, `move-up`, `move-down`, `move-top` and
/// `remove`.
pub fn entry(what: &str, id: &str) -> Name {
    Name::of("agent-profile", format_args!("{what}-{id}"))
}

/// `none` is one of them too.
pub fn color(key: &str) -> Name {
    Name::of("agent-profile-color-cell", key)
}

/// `default` is one of them too.
pub fn glyph(key: &str) -> Name {
    Name::of("agent-profile-icon-cell", key)
}

pub fn mode(id: &str) -> Name {
    Name::of("agent-profile-mode-option", id)
}

pub fn level(id: &str) -> Name {
    Name::of("agent-profile-thinking-option", id)
}

pub fn option(key: &str) -> Name {
    Name::of("agent-profile-feature-row", key)
}

/// What is pressed in the row of an option.
pub fn option_control(key: &str) -> Name {
    Name::of("agent-profile-feature", key)
}

/// One of what an option can be.
pub fn option_choice(key: &str, value: &str) -> Name {
    Name::of("agent-profile-feature", format_args!("{key}-{value}"))
}
