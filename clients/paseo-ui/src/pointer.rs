//! What people point with.

use gpui::{App, Global, Window};

use crate::layout::Sizing;
use crate::popup::is_compact;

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

    pub fn of(cx: &App) -> Self {
        *cx.global()
    }

    pub fn is_finger(self) -> bool {
        self == Self::Finger
    }
}

/// Whether what is pressed has to be large enough for a finger.
pub fn sizing(window: &Window, cx: &App) -> Sizing {
    if is_compact(window) || Pointer::of(cx).is_finger() {
        Sizing::Touch
    } else {
        Sizing::Pointer
    }
}
