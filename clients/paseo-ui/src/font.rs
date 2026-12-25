//! The font of the interface.

use std::borrow::Cow;

use gpui::{App, SharedString};

/// The system's own, as in the original.
#[cfg(not(target_family = "wasm"))]
const FAMILY: &str = ".SystemUIFont";

/// GPUI can't draw with the fonts that a browser has, so the page brings one.
#[cfg(target_family = "wasm")]
const FAMILY: &str = "Inter";

#[cfg(not(target_family = "wasm"))]
const FILES: [&[u8]; 0] = [];

#[cfg(target_family = "wasm")]
const FILES: [&[u8]; 1] = [include_bytes!("../assets/fonts/Inter-Regular.ttf")];

pub(crate) fn init(cx: &App) {
    if FILES.is_empty() {
        return;
    }
    cx.text_system()
        .add_fonts(FILES.map(Cow::Borrowed).to_vec())
        .expect("the fonts of the app can be read");
}

pub(crate) fn family() -> SharedString {
    FAMILY.into()
}
