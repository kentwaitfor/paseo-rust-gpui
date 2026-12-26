//! The keyboard shortcuts of the app, as the interface needs them.

mod dialog;
mod hint;
mod keys;
mod numbers;
mod pressed;
mod store;

use gpui::prelude::*;
use gpui::{App, Div, Global, Modifiers, Pixels, Window, div};
use paseo_shortcuts::{Platform, Press};

use crate::card::line;
use crate::pointer::Pointer;
use crate::shortcut::{Keyboard, badge};
use crate::theme::ActiveTheme;

pub use dialog::{CONTENT, DIALOG, SEARCH, ShortcutsDialog, row_name};
pub use hint::{KeyHint, written};
pub use keys::{
    Answers, COMMAND_CENTER, MESSAGE_INPUT, Own, TERMINAL, TEXT_FIELD, WEB_PAGE, answer, find_own,
    run, run_unused, unless_held,
};
pub(crate) use keys::{hear_key, hold, lose_keys};
pub use numbers::{NUMBERS_DELAY, Numbers, holds};
pub use pressed::pressed;
pub use store::{Recording, ShortcutStore};

struct Runs(Platform);

impl Global for Runs {}

/// Where the app runs, and what the person changed. It needs the keyboard and the storage of the app.
pub(crate) fn init(cx: &mut App) {
    cx.set_global(Runs(Platform {
        is_mac: Keyboard::of(cx) == Keyboard::Mac,
        is_desktop: cfg!(not(target_family = "wasm")),
    }));
    store::init(cx);
    numbers::init(cx);
    keys::init(cx);
}

/// What the app runs on. Only a browser has shortcuts of its own that are in the way.
pub fn platform(cx: &App) -> Platform {
    cx.global::<Runs>().0
}

/// Goes on as if the app ran somewhere else.
#[cfg(feature = "driver")]
pub fn pretend(platform: Platform, cx: &mut App) {
    cx.set_global(Runs(platform));
}

/// Whether there is a keyboard that shortcuts are for. Paseo guesses it from what people point with.
pub fn has_keyboard(cx: &App) -> bool {
    !Pointer::of(cx).is_finger()
}

/// Modifiers without another key.
pub fn held(modifiers: Modifiers) -> Press {
    Press {
        ctrl: modifiers.control,
        alt: modifiers.alt,
        shift: modifiers.shift,
        meta: modifiers.platform,
        ..Press::default()
    }
}

/// Keys after each other, each in a frame of its own. They are written already.
pub fn draw_keys(keys: Vec<String>, window: &Window, cx: &App) -> Div {
    let line = line(cx.theme().font_sizes.sm, window);
    in_frames(keys, line, cx)
}

fn in_frames(keys: Vec<String>, line: Pixels, cx: &App) -> Div {
    let badges = keys.into_iter();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .children(badges.map(|keys| badge(keys, line, cx.theme())))
}
