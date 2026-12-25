//! The keyboard shortcuts of the app, as the interface shows them.

mod dialog;

use gpui::App;
use paseo_shortcuts::Platform;

use crate::shortcut::Keyboard;

pub use dialog::{CONTENT, DIALOG, SEARCH, ShortcutsDialog, row_name};

/// What the app runs on. Only a browser has shortcuts of its own that are in the way.
pub fn platform(cx: &App) -> Platform {
    Platform {
        is_mac: Keyboard::of(cx) == Keyboard::Mac,
        is_desktop: cfg!(not(target_family = "wasm")),
    }
}
