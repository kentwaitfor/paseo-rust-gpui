//! The fonts of the interface.

use std::borrow::Cow;
#[cfg(target_os = "linux")]
use std::{process::Command, sync::LazyLock};

use gpui::{App, Font, Global, Pixels, SharedString, Window, font, px};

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

/// What Paseo asks a browser for, and then what a browser takes if none of them is there.
const CODE_FAMILIES: [&str; 8] = [
    "SFMono-Regular",
    "Menlo",
    "Monaco",
    "Consolas",
    "Liberation Mono",
    "Courier New",
    "DejaVu Sans Mono",
    "Noto Sans Mono",
];

struct Code(SharedString);

impl Global for Code {}

pub(crate) fn init(cx: &mut App) {
    add_files(cx);
    let installed = cx.text_system().all_font_names();
    let is_there = |family: &&str| installed.iter().any(|name| name == family);
    let family = CODE_FAMILIES.into_iter().find(is_there);
    cx.set_global(Code(family.unwrap_or("monospace").into()));
}

/// The family of code, whose letters are all equally wide.
pub fn code(cx: &App) -> SharedString {
    cx.global::<Code>().0.clone()
}

/// The height that a browser gives to a line of the interface that asks for none.
pub fn line_height(size: Pixels, window: &Window) -> Pixels {
    let texts = window.text_system();
    let font: Font = font(family());
    let font = texts.resolve_font(&font);
    let above = texts.ascent(font, size);
    let below = texts.descent(font, size).abs();
    // It rounds both to whole pixels of the screen.
    let scale = window.scale_factor();
    let round = |part: Pixels| px((f32::from(part) * scale).round() / scale);
    round(above) + round(below)
}

fn add_files(cx: &App) {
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
