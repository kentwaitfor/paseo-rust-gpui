//! The font of the interface.

use std::borrow::Cow;

use gpui::{App, Pixels, SharedString, Window, px};

/// The system's own, as in the original.
#[cfg(not(target_family = "wasm"))]
const FAMILY: &str = ".SystemUIFont";

/// GPUI can't draw with the fonts that a browser has, so the page brings one.
#[cfg(target_family = "wasm")]
const FAMILY: &str = "Inter";

#[cfg(not(target_family = "wasm"))]
const FILES: [&[u8]; 0] = [];

#[cfg(target_family = "wasm")]
const FILES: [&[u8]; 2] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
];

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

/// The height of a line of the base size and of the small one, where Paseo leaves it to the browser.
/// Browsers round it to whole pixels. Measured on a Mac.
pub(crate) fn lines(window: &Window) -> (Pixels, Pixels) {
    if window.scale_factor() < 2. {
        (px(17.), px(15.))
    } else {
        (px(16.5), px(14.))
    }
}

/// How far a browser's line of this size reaches above and below the line that letters stand on.
/// It rounds both to whole pixels of the screen.
pub(crate) fn reach(size: Pixels, window: &Window) -> (Pixels, Pixels) {
    let texts = window.text_system();
    let font = texts.resolve_font(&window.text_style().font());
    let scale = window.scale_factor();
    let round = |part: Pixels| px((f32::from(part) * scale).round() / scale);
    (
        round(texts.ascent(font, size)),
        round(texts.descent(font, size).abs()),
    )
}
