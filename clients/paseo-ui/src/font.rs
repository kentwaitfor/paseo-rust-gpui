//! The font of the interface.

use std::borrow::Cow;
#[cfg(target_os = "linux")]
use std::{process::Command, sync::LazyLock};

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

#[cfg(not(target_os = "linux"))]
pub(crate) fn family() -> SharedString {
    FAMILY.into()
}

/// GPUI looks for the system's font itself, but then has no bold letters. This one is what a browser takes.
#[cfg(target_os = "linux")]
pub(crate) fn family() -> SharedString {
    static SYSTEM: LazyLock<SharedString> =
        LazyLock::new(|| system_family().unwrap_or_else(|| FAMILY.into()));
    SYSTEM.clone()
}

#[cfg(target_os = "linux")]
fn system_family() -> Option<SharedString> {
    let mut ask = Command::new("fc-match");
    let answer = ask
        .args(["-f", "%{family[0]}", "system-ui"])
        .output()
        .ok()?;
    let family = String::from_utf8(answer.stdout).ok()?;
    (answer.status.success() && !family.is_empty()).then(|| family.into())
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
