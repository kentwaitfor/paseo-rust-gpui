//! The names of what this crate draws. They are Paseo's test IDs, except where it says so.

use paseo_ui::names::Name;

pub const ADD_HOST: Name = Name::new("add-host-modal");

pub const MODE: Name = Name::new("direct-mode");
pub const MODE_FORM: Name = Name::new("direct-mode-form");
pub const MODE_URI: Name = Name::new("direct-mode-uri");

pub const HOST: Name = Name::new("direct-host-input");
pub const PORT: Name = Name::new("direct-port-input");
pub const TLS: Name = Name::new("direct-ssl-toggle");
pub const TLS_CHECKED: Name = Name::new("direct-ssl-toggle-checked");
pub const PASSWORD: Name = Name::new("direct-password-input");
pub const PASSWORD_EYE: Name = Name::new("direct-password-visibility-toggle");
pub const URI: Name = Name::new("direct-host-uri-input");
pub const PROMPT: Name = Name::new("direct-uri-password-input");
/// Not in Paseo.
pub const PROMPT_EYE: Name = Name::new("direct-uri-password-visibility-toggle");

/// Not in Paseo.
pub const FAILURE: Name = Name::new("direct-host-error");
pub const REFUSAL: Name = Name::new("direct-host-refusal");
pub const REFUSAL_DESCRIPTION: Name = Name::new("direct-host-refusal-description");
pub const REFUSAL_FROM_HOST: Name = Name::new("direct-host-refusal-host-message");
/// Not in Paseo.
pub const CANCEL: Name = Name::new("direct-host-cancel");
pub const SUBMIT: Name = Name::new("direct-host-submit");

pub const REFUSED: Name = Name::new("host-refusal-sheet");
pub const REFUSED_HOST: Name = Name::new("host-refusal-sheet-host");
pub const REFUSED_DESCRIPTION: Name = Name::new("host-refusal-sheet-description");
pub const REFUSED_FROM_HOST: Name = Name::new("host-refusal-sheet-host-message");
pub const REFUSED_ERROR: Name = Name::new("host-refusal-sheet-error");
pub const REFUSED_DISMISS: Name = Name::new("host-refusal-sheet-dismiss");
pub const REFUSED_SUBMIT: Name = Name::new("host-refusal-sheet-submit");
pub const REFUSED_RETRY: Name = Name::new("host-refusal-sheet-primary-action");
pub const HOST_PASSWORD: Name = Name::new("host-password-input");
pub const HOST_PASSWORD_EYE: Name = Name::new("host-password-visibility-toggle");
pub const HOST_PASSWORD_ERROR: Name = Name::new("host-password-field-error");
