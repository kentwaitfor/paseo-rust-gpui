//! The keyboard shortcuts of the app, as the interface needs them and shows them.

mod dialog;
mod hint;
mod keys;
mod numbers;
mod pressed;
mod store;

use gpui::App;
use paseo_shortcuts::Platform;

use crate::shortcut::Keyboard;

pub use dialog::{CONTENT, DIALOG, SEARCH, ShortcutsDialog, row_name};
pub use hint::{KeyHint, written};
pub use keys::{
    Answers, COMMAND_CENTER, MESSAGE_INPUT, Own, TERMINAL, TEXT_FIELD, answer, find_own, run,
};
pub(crate) use keys::{hear_key, hold, lose_keys};
pub use numbers::{NUMBERS_DELAY, Numbers, holds};
pub use pressed::pressed;
pub use store::{Recording, ShortcutStore};

/// It needs the storage of the app.
pub(crate) fn init(cx: &mut App) {
    store::init(cx);
    numbers::init(cx);
    keys::init(cx);
}

/// What the app runs on. Only a browser has shortcuts of its own that are in the way.
pub fn platform(cx: &App) -> Platform {
    Platform {
        is_mac: Keyboard::of(cx) == Keyboard::Mac,
        is_desktop: cfg!(not(target_family = "wasm")),
    }
}
