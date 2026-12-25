//! The font of a terminal.

use gpui::{App, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, SharedString, px};
use paseo_terminal::drawing::{CellSize, FontSize};

/// Paseo's list, from which the first one that is installed is taken.
pub const FAMILIES: [&str; 13] = [
    "JetBrains Mono",
    "JetBrainsMono Nerd Font",
    "JetBrainsMono NF",
    "MesloLGM Nerd Font",
    "MesloLGM NF",
    "Hack Nerd Font",
    "FiraCode Nerd Font",
    "Symbols Nerd Font",
    "SF Mono",
    "Menlo",
    "Monaco",
    "Consolas",
    "Liberation Mono",
];

pub const SIZE: f32 = 13.;

/// A family and a size. The other families of the list have the characters that it lacks.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalFont {
    family: SharedString,
    fallbacks: FontFallbacks,
    size: f32,
}

impl TerminalFont {
    /// `families` as a person may choose them, with commas between them. Without any it is Paseo's
    /// list.
    pub fn new(families: Option<&str>, size: Option<f32>, cx: &App) -> Self {
        let chosen: Vec<&str> = families
            .unwrap_or_default()
            .split(',')
            .map(|name| name.trim().trim_matches(['"', '\'']))
            .filter(|name| !name.is_empty())
            .collect();
        let families = if chosen.is_empty() {
            &FAMILIES[..]
        } else {
            &chosen
        };
        let installed = cx.text_system().all_font_names();
        let mut found: Vec<String> = families
            .iter()
            .filter(|family| installed.iter().any(|name| name == *family))
            .map(ToString::to_string)
            .collect();
        let family = if found.is_empty() {
            any_monospace(&installed)
        } else {
            found.remove(0).into()
        };
        Self {
            family,
            fallbacks: FontFallbacks::from_fonts(found),
            size: size
                .filter(|size| size.is_finite() && *size > 0.)
                .unwrap_or(SIZE),
        }
    }

    pub fn size(&self) -> f32 {
        self.size
    }

    pub(crate) fn font(&self, bold: bool, italic: bool) -> Font {
        Font {
            family: self.family.clone(),
            // One letter for each cell.
            features: FontFeatures::disable_ligatures(),
            fallbacks: Some(self.fallbacks.clone()),
            weight: if bold {
                FontWeight::BOLD
            } else {
                FontWeight::NORMAL
            },
            style: if italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
        }
    }

    /// `None` if the system has no font at all.
    pub fn cell(&self, scale: f32, cx: &App) -> Option<CellSize> {
        let (texts, size) = (cx.text_system(), px(self.size));
        let font = texts.resolve_font(&self.font(false, false));
        let font = FontSize {
            size: self.size,
            advance: f32::from(texts.advance(font, size, 'W').ok()?.width),
            ascent: f32::from(texts.ascent(font, size)),
            descent: f32::from(texts.descent(font, size)).abs(),
        };
        CellSize::of(font, scale)
    }
}

/// What a browser takes for `monospace` depends on the system, and GPUI can't ask for it. The last
/// one comes with the web page, where a family that is missing would stop the app.
fn any_monospace(installed: &[String]) -> SharedString {
    [
        "DejaVu Sans Mono",
        "Noto Sans Mono",
        "Courier New",
        "Courier",
        "JetBrains Mono NL",
    ]
    .into_iter()
    .find(|family| installed.iter().any(|name| name == family))
    .map_or_else(|| "monospace".into(), SharedString::from)
}
