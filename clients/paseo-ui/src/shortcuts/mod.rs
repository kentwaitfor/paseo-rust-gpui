//! The keyboard shortcuts of the app, as the interface needs them and shows them.

mod dialog;
mod store;

use gpui::App;
use paseo_shortcuts::Platform;

use crate::shortcut::Keyboard;

pub use dialog::{CONTENT, DIALOG, SEARCH, ShortcutsDialog, row_name};
pub(crate) use store::init;
pub use store::{Recording, ShortcutStore};

/// What the app runs on. Only a browser has shortcuts of its own that are in the way.
pub fn platform(cx: &App) -> Platform {
    Platform {
        is_mac: Keyboard::of(cx) == Keyboard::Mac,
        is_desktop: cfg!(not(target_family = "wasm")),
    }
}
