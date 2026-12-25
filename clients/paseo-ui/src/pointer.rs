//! What people point with.

use gpui::{App, Global};

/// The main way to point on this device. In a browser, only the page can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pointer {
    /// Exact, and it can rest over something without a press.
    Mouse,
    Finger,
}

impl Global for Pointer {}

impl Pointer {
    pub const NATIVE: Self = if cfg!(target_os = "ios") {
        Self::Finger
    } else {
        Self::Mouse
    };

    pub(crate) fn of(cx: &App) -> Self {
        *cx.global()
    }

    pub(crate) fn is_finger(self) -> bool {
        self == Self::Finger
    }
}
