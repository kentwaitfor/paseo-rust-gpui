//! What the user set for sending messages.

use gpui::{App, Global};
use paseo_composer::{SendBehavior, SendKey};

/// Set this whenever the user sets something else. Without it, all is as in a new app.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sending {
    /// What a message does while the agent works.
    pub behavior: SendBehavior,
    pub key: SendKey,
}

impl Global for Sending {}

impl Sending {
    pub(crate) fn of(cx: &App) -> Self {
        cx.try_global().copied().unwrap_or_default()
    }

    /// The boxes follow at once.
    pub fn set(self, cx: &mut App) {
        if Self::of(cx) != self {
            cx.set_global(self);
        }
    }
}
