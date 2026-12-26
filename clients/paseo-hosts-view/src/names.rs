//! The names of what this crate draws. They are Paseo's test IDs, except where it says so.

use paseo_ui::names::Name;

pub const ADD_HOST: Name = Name::new("add-host-modal");

pub const WAYS: Name = Name::new("add-host-method-modal");
pub const WAY_DIRECT: Name = Name::new("add-host-method-direct");
pub const WAY_LINK: Name = Name::new("add-host-method-pair-link");
pub const WAY_SSH: Name = Name::new("add-host-method-remote-ssh");

pub const REMOTE_SSH: Name = Name::new("add-remote-ssh-host-modal");
pub const SSH_HOST: Name = Name::new("remote-ssh-target-input");
pub const SSH_FAILURE: Name = Name::new("remote-ssh-target-error");
pub const SSH_PASSWORD: Name = Name::new("remote-ssh-password-input");
pub const SSH_PASSWORD_EYE: Name = Name::new("remote-ssh-password-visibility-toggle");
pub const SSH_REFUSAL: Name = Name::new("remote-ssh-refusal");
pub const SSH_REFUSAL_DESCRIPTION: Name = Name::new("remote-ssh-refusal-description");
pub const SSH_REFUSAL_FROM_HOST: Name = Name::new("remote-ssh-refusal-host-message");
/// Not in Paseo.
pub const SSH_CANCEL: Name = Name::new("remote-ssh-cancel");
pub const SSH_SUBMIT: Name = Name::new("remote-ssh-submit");

pub const PAIR: Name = Name::new("pair-link-modal");
pub const LINK: Name = Name::new("pair-link-input");
/// Not in Paseo.
pub const LINK_FAILURE: Name = Name::new("pair-link-error");
pub const LINK_REFUSAL: Name = Name::new("pair-link-refusal");
pub const LINK_REFUSAL_DESCRIPTION: Name = Name::new("pair-link-refusal-description");
pub const LINK_REFUSAL_FROM_HOST: Name = Name::new("pair-link-refusal-host-message");
pub const LINK_PASSWORD: Name = Name::new("pair-link-password-input");
/// Not in Paseo.
pub const LINK_PASSWORD_EYE: Name = Name::new("pair-link-password-visibility-toggle");
pub const LINK_CANCEL: Name = Name::new("pair-link-cancel");
pub const LINK_SUBMIT: Name = Name::new("pair-link-submit");

pub const TRUST: Name = Name::new("host-confirmation");
pub const TRUST_CANCEL: Name = Name::new("host-confirmation-cancel");
pub const TRUST_CONNECT: Name = Name::new("host-confirmation-connect");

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
