//! The fonts of the interface.

use std::borrow::Cow;
use std::cell::RefCell;
#[cfg(target_os = "linux")]
use std::{process::Command, sync::LazyLock};

use crate::content::formula;

use gpui::{App, Font, Global, Pixels, SharedString, Window, font, px};

/// The system's own, as in the original.
#[cfg(not(target_family = "wasm"))]
const FAMILY: &str = ".SystemUIFont";

/// GPUI can't draw with the fonts that a browser has, so the page brings one.
#[cfg(target_family = "wasm")]
const FAMILY: &str = PAGE_FAMILY;

#[cfg(any(target_family = "wasm", test))]
const PAGE_FAMILY: &str = "Inter";

#[cfg(not(target_family = "wasm"))]
const FILES: [&[u8]; 0] = [];

#[cfg(target_family = "wasm")]
const FILES: [&[u8]; 3] = PAGE_FILES;

/// All that the page has to draw with. A test sees whether every family is among them.
#[cfg(any(target_family = "wasm", test))]
const PAGE_FILES: [&[u8]; 3] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMonoNL-Regular.ttf"),
];

/// What Paseo asks a browser for, and then what a browser takes if none of them is there. The page
/// brings the last one, because text in a family that is missing would stop the app.
const CODE_FAMILIES: [&str; 9] = [
    "SFMono-Regular",
    "Menlo",
    "Monaco",
    "Consolas",
    "Liberation Mono",
    "Courier New",
    "DejaVu Sans Mono",
    "Noto Sans Mono",
    "JetBrains Mono NL",
];

/// Names that stand for whatever the system has.
const OF_THE_INTERFACE: [&str; 5] = [
    "system-ui",
    "-apple-system",
    "BlinkMacSystemFont",
    "ui-sans-serif",
    "sans-serif",
];
const OF_CODE: [&str; 2] = ["ui-monospace", "monospace"];

/// What a browser takes for `monospace`. It depends on the system, and GPUI can't ask for it.
const PLAIN_CODE_FAMILIES: [&str; 6] = [
    "Menlo",
    "DejaVu Sans Mono",
    "Noto Sans Mono",
    "Courier New",
    "Courier",
    "JetBrains Mono NL",
];

/// What a browser writes with in a field that nobody gave a font.
const FIELD_FAMILIES: [&str; 2] = ["Arial", "Liberation Sans"];

thread_local! {
    /// The family of the interface again, for [`line_height`], which only knows the window. GPUI draws
    /// all of them on one thread.
    static CHOSEN: RefCell<Option<SharedString>> = const { RefCell::new(None) };
}

/// Pictures with text find the page's fonts here. The names are those that GPUI asks for.
#[cfg(target_family = "wasm")]
pub struct PageFonts;

#[cfg(target_family = "wasm")]
impl gpui::AssetSource for PageFonts {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let [regular, medium, _] = PAGE_FILES;
        Ok(match path {
            "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf" => Some(regular.into()),
            "fonts/lilex/Lilex-Regular.ttf" => Some(medium.into()),
            _ => None,
        })
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

struct Families {
    installed: Vec<String>,
    interface: SharedString,
    code: SharedString,
}

impl Global for Families {}

/// What a page has where Paseo says nothing about the font.
struct Plain {
    code: SharedString,
    field: SharedString,
}

impl Global for Plain {}

pub(crate) fn init(cx: &mut App) {
    add_files(cx);
    let installed = cx.text_system().all_font_names();
    let plain = |families| first_of(families, &installed).map(SharedString::from);
    let code = own_code(&installed);
    cx.set_global(Plain {
        code: plain(&PLAIN_CODE_FAMILIES).unwrap_or_else(|| code.clone()),
        field: plain(&FIELD_FAMILIES).unwrap_or_else(family),
    });
    CHOSEN.take();
    let families = Families {
        interface: family(),
        code,
        installed,
    };
    cx.set_global(families);
}

/// Takes the first family of each list that the device has, and the app's own if it has none. Text
/// in a family that is missing would stop the app.
pub fn choose(interface: &[String], code: &[String], cx: &mut App) {
    let interface = first(interface, cx).unwrap_or_else(family);
    let code = code_of(code, cx);
    let families = cx.global::<Families>();
    if families.interface != interface || families.code != code {
        CHOSEN.set(Some(interface.clone()));
        let families = cx.global_mut::<Families>();
        (families.interface, families.code) = (interface, code);
        cx.refresh_windows();
    }
}

/// The family that code would have with this list.
pub fn code_of(wanted: &[String], cx: &App) -> SharedString {
    first(wanted, cx).unwrap_or_else(|| own_code(&cx.global::<Families>().installed))
}

fn first(wanted: &[String], cx: &App) -> Option<SharedString> {
    let families = cx.global::<Families>();
    wanted.iter().find_map(|wanted| {
        let is_it = |name: &&str| name.eq_ignore_ascii_case(wanted);
        if OF_THE_INTERFACE.iter().any(&is_it) {
            return Some(family());
        }
        if OF_CODE.iter().any(is_it) {
            return Some(own_code(&families.installed));
        }
        let mut installed = families.installed.iter().map(String::as_str);
        installed.find(is_it).map(|name| name.to_owned().into())
    })
}

fn own_code(installed: &[String]) -> SharedString {
    code_family(installed).map_or_else(family, SharedString::from)
}

fn code_family(installed: &[String]) -> Option<&'static str> {
    first_of(&CODE_FAMILIES, installed)
}

fn first_of(families: &[&'static str], installed: &[String]) -> Option<&'static str> {
    let is_there = |family: &&&str| installed.iter().any(|name| name == *family);
    families.iter().find(is_there).copied()
}

/// The family of code where Paseo names none.
pub(crate) fn plain_code(cx: &App) -> SharedString {
    cx.global::<Plain>().code.clone()
}

/// The family of a field where Paseo names none.
pub(crate) fn plain_field(cx: &App) -> SharedString {
    cx.global::<Plain>().field.clone()
}

/// The family of everything that names no other.
pub fn interface(cx: &App) -> SharedString {
    cx.global::<Families>().interface.clone()
}

/// The family of code, whose letters are all equally wide.
pub fn code(cx: &App) -> SharedString {
    cx.global::<Families>().code.clone()
}

/// The height that a browser gives to a line of the interface that asks for none. It depends on the
/// font that the person chose.
pub fn line_height(size: Pixels, window: &Window) -> Pixels {
    let chosen = CHOSEN.with_borrow(Clone::clone);
    line_height_in(chosen.unwrap_or_else(family), size, window)
}

/// The same for text in another family.
pub(crate) fn line_height_in(family: SharedString, size: Pixels, window: &Window) -> Pixels {
    let texts = window.text_system();
    let font: Font = font(family);
    let font = texts.resolve_font(&font);
    let above = texts.ascent(font, size);
    let below = texts.descent(font, size).abs();
    // It rounds both to whole pixels of the screen.
    let scale = window.scale_factor();
    let round = |part: Pixels| px((f32::from(part) * scale).round() / scale);
    round(above) + round(below)
}

fn add_files(cx: &App) {
    let files = FILES.into_iter().map(Cow::Borrowed);
    let files = files.chain(formula::files().map(Cow::Owned));
    cx.text_system()
        .add_fonts(files.collect())
        .expect("the fonts of the app can be read");
}

/// The family of the interface as long as nobody chose another one.
#[cfg(not(target_os = "linux"))]
pub fn family() -> SharedString {
    FAMILY.into()
}

/// GPUI looks for the system's font itself, but then has no bold letters. This one is what a browser takes.
#[cfg(target_os = "linux")]
pub fn family() -> SharedString {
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
pub fn lines(window: &Window) -> (Pixels, Pixels) {
    if window.scale_factor() < 2. {
        (px(17.), px(15.))
    } else {
        (px(16.5), px(14.))
    }
}

/// How far a browser's line of this size reaches above and below the line that letters stand on.
/// It rounds both to whole pixels of the screen.
pub(crate) fn reach(size: Pixels, window: &Window) -> (Pixels, Pixels) {
    reach_of(&window.text_style().font(), size, window)
}

/// The same for a font that is known. What floats has to use it when it is painted, because GPUI
/// then no longer knows the font around it, and the system's font is missing in browsers.
pub(crate) fn reach_of(font: &Font, size: Pixels, window: &Window) -> (Pixels, Pixels) {
    let texts = window.text_system();
    let font = texts.resolve_font(font);
    let scale = window.scale_factor();
    let round = |part: Pixels| px((f32::from(part) * scale).round() / scale);
    (
        round(texts.ascent(font, size)),
        round(texts.descent(font, size).abs()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of the families in a font file, from its `name` table.
    fn families(file: &[u8]) -> Vec<String> {
        let number = |at: usize| usize::from(u16::from_be_bytes([file[at], file[at + 1]]));
        let long = |at: usize| (number(at) << 16) + number(at + 2);
        let table = (0..number(4))
            .map(|at| 12 + 16 * at)
            .find(|at| &file[*at..at + 4] == b"name")
            .map(|at| long(at + 8))
            .expect("a font has names");
        let texts = table + number(table + 4);
        (0..number(table + 2))
            .map(|at| table + 6 + 12 * at)
            // The family, in the encoding of Windows.
            .filter(|at| number(*at) == 3 && matches!(number(at + 6), 1 | 16))
            .map(|at| {
                let start = texts + number(at + 10);
                let units: Vec<u16> = file[start..start + number(at + 8)]
                    .as_chunks()
                    .0
                    .iter()
                    .map(|unit| u16::from_be_bytes(*unit))
                    .collect();
                String::from_utf16_lossy(&units)
            })
            .collect()
    }

    /// GPUI stops the app at the first text in a family that it can't find.
    #[test]
    fn the_page_brings_every_family_it_draws_with() {
        let brought: Vec<String> = PAGE_FILES.into_iter().flat_map(families).collect();
        assert!(brought.iter().any(|name| name == PAGE_FAMILY));
        assert_eq!(code_family(&brought), Some("JetBrains Mono NL"));
    }
}
