//! The keyboard shortcuts of the app, as the interface needs them.

mod dialog;
mod store;

use gpui::prelude::*;
use gpui::{App, Div, Global, Keystroke, Modifiers, Window, div};
use paseo_shortcuts::{Platform, Press};

use crate::card::line;
use crate::pointer::Pointer;
use crate::shortcut::{Keyboard, badge};
use crate::theme::ActiveTheme;

pub use dialog::{CONTENT, DIALOG, SEARCH, ShortcutsDialog, row_name};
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

/// A key as a browser would tell about it. Its place on the keyboard stays unknown, except for keys
/// that write nothing.
pub fn press(keystroke: &Keystroke, window: &Window) -> Press {
    let key = keystroke.key.as_str();
    let named = match key {
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "enter" => "Enter",
        "space" => "Space",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "escape" => "Escape",
        "tab" => "Tab",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "insert" => "Insert",
        _ => "",
    };
    let is_function = key.len() > 1 && key[1..].parse::<u8>().is_ok() && key.starts_with('f');
    let (key, place) = match named {
        "Space" => (" ".into(), named.into()),
        "" if is_function => (key.to_uppercase(), key.to_uppercase()),
        "" => (key.to_owned(), String::new()),
        _ => (named.into(), named.into()),
    };
    let held = held(keystroke.modifiers);
    Press {
        key,
        place,
        // With a sign that needs it, GPUI leaves it out.
        shift: held.shift || window.modifiers().shift,
        ..held
    }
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
    let badges = keys.into_iter();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .children(badges.map(|keys| badge(keys, line, cx.theme())))
}
