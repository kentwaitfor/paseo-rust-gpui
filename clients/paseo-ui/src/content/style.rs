//! Sizes and colors of the content, as Paseo derives them from its theme.

use gpui::{App, Hsla, SharedString};
use paseo_content::markdown::Admonition;
use paseo_highlight::{Appearance, Colors, Styles};

use super::face::{Face, FaceKind};
use super::passage::Look;
use crate::color::Color;
use crate::font;
use crate::theme::{Scheme, Theme};

/// What a place asks of the content that it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Density {
    /// Smaller text, for places that show little of it.
    pub is_small: bool,
    pub is_muted: bool,
    /// Whether the window is narrow. Then the parts are closer, and buttons have their size for a
    /// finger.
    pub is_narrow: bool,
}

/// What the user chose for content: the families of text and of code, and the colors of code.
#[derive(Debug, Clone, PartialEq)]
pub struct Choices {
    pub ui: SharedString,
    pub mono: SharedString,
    pub syntax: paseo_highlight::Theme,
}

impl Choices {
    /// What the user chose in the settings, or else what the app uses.
    pub fn of(cx: &App) -> Self {
        Self {
            ui: font::interface(cx),
            mono: font::code(cx),
            syntax: paseo_highlight::Theme::One,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Style {
    pub choices: Choices,
    pub density: Density,
    syntax: &'static Colors,
    pub size: f32,
    pub code_size: f32,
    /// After each block.
    pub gap: f32,
    pub text: Hsla,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub strike: Hsla,
    pub link: Hsla,
    pub code_surface: Hsla,
    pub quote_surface: Hsla,
    pub quote_edge: Hsla,
    pub border: Hsla,
    pub even_row: Hsla,
    pub odd_row: Hsla,
    pub accent: Hsla,
    /// The mark in a checkbox.
    pub check: Hsla,
    pub error: Hsla,
    pub formula_error: Hsla,
    /// How selected text looks, and how it does where the original leaves this to the system.
    pub selected: Marking,
    pub selected_plainly: Marking,
    /// How a match looks that somebody looked for.
    pub found: Marking,
    admonitions: [Hsla; 5],
}

/// The library that draws the original's Markdown has these of its own.
pub(crate) const QUOTE_EDGE: f32 = 3.;
pub(crate) const QUOTE_PADDING: f32 = 12.;
pub(crate) const QUOTE_INDENT: f32 = 8.;
pub(crate) const LIST_INDENT: f32 = 20.;
pub(crate) const ITEM_GAP: f32 = 4.;
pub(crate) const CODE_PADDING: f32 = 12.;
pub(crate) const CODE_RADIUS: f32 = 8.;
pub(crate) const CELL_PADDING: [f32; 2] = [12., 8.];
pub(crate) const TABLE_RADIUS: f32 = 6.;
pub(crate) const TABLE_BORDER: f32 = 1.;
pub(crate) const PICTURE_HEIGHT: f32 = 320.;
pub(crate) const PICTURE_RADIUS: f32 = 8.;
/// How wide a video is if it is one high.
pub(crate) const VIDEO_ASPECT: f32 = 16. / 9.;
pub(crate) const CHECKBOX: f32 = 14.;
/// Around a formula of its own.
pub(crate) const FORMULA_PADDING: f32 = 8.;
const STRIKE: u32 = 0x9ca3af;
/// KaTeX's own.
const FORMULA_ERROR: u32 = 0xcc0000;
/// Chromium marks a checkbox with this where white would be hard to see.
const DARK_CHECK: u32 = 0x3b3b3b;

/// How selected text looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Marking {
    pub ground: Hsla,
    /// The color of the letters, if it is another one then.
    pub letters: Option<Hsla>,
}

impl Marking {
    /// As Chromium draws it, which is the same in all themes. The original doesn't tell it that a theme is dark. On a Mac
    /// this is for the blue accent, because GPUI doesn't tell which one the user chose.
    fn of_the_system() -> Self {
        let is_apple = cfg!(any(target_os = "macos", target_os = "ios"));
        let ground = if is_apple {
            Color::hex(0x80bcfe).alpha(0.6)
        } else {
            Color::hex(0x0041c6).alpha(0.8)
        };
        Self {
            ground: ground.into(),
            letters: (!is_apple).then(|| Color::WHITE.into()),
        }
    }
}

impl Style {
    pub fn new(theme: &Theme, choices: Choices, density: Density) -> Self {
        let colors = &theme.colors;
        let sizes = theme.font_sizes;
        Self {
            syntax: choices.syntax.colors(match theme.scheme {
                Scheme::Light => Appearance::Light,
                Scheme::Dark => Appearance::Dark,
            }),
            choices,
            density,
            size: f32::from(if density.is_small {
                sizes.base
            } else {
                sizes.content
            }),
            code_size: f32::from(sizes.code),
            gap: if density.is_narrow { 12. } else { 16. },
            text: if density.is_muted {
                colors.foreground_muted
            } else {
                colors.foreground
            }
            .into(),
            foreground: colors.foreground.into(),
            muted: colors.foreground_muted.into(),
            strike: Color::hex(STRIKE).into(),
            link: colors.accent_bright.into(),
            code_surface: colors.surface2.into(),
            quote_surface: colors.surface1.into(),
            quote_edge: colors.surface2.into(),
            border: colors.border.into(),
            even_row: colors.surface0.into(),
            odd_row: colors.surface1.into(),
            accent: colors.accent.into(),
            check: if colors.accent.contrast(Color::WHITE) < 3. {
                Color::hex(DARK_CHECK)
            } else {
                Color::WHITE
            }
            .into(),
            error: colors.destructive.into(),
            formula_error: Color::hex(FORMULA_ERROR).into(),
            selected: Marking {
                ground: colors.terminal.selection_background.into(),
                letters: None,
            },
            selected_plainly: Marking::of_the_system(),
            found: Marking {
                ground: colors.signals.status_warning.into(),
                letters: Some(colors.surface0.into()),
            },
            admonitions: [
                colors.accent_bright.into(),
                colors.signals.status_success.into(),
                colors.signals.status_merged.into(),
                colors.signals.status_warning.into(),
                colors.signals.status_danger.into(),
            ],
        }
    }

    /// The color of a piece of code. The original gives one with several styles the color of text.
    pub fn code_color(&self, styles: Option<&Styles>) -> Hsla {
        match styles.and_then(Styles::single) {
            Some(style) => self.color_of(style),
            None => self.foreground,
        }
    }

    pub fn color_of(&self, style: paseo_highlight::Style) -> Hsla {
        Color::hex(self.syntax.of(style).0).into()
    }

    pub fn line_height(&self) -> f32 {
        (self.size * 1.4).round()
    }

    /// The size of a heading and the height of its lines.
    pub fn heading(&self, level: u8) -> (f32, f32) {
        let scale = match level {
            1 => 1.6,
            2 => 1.4,
            3 => 1.2,
            4 => 1.1,
            _ => 1.,
        };
        // As JavaScript multiplies them, so that halves are rounded the same way.
        let size = f64::from(self.size) * scale;
        (size.round() as f32, (size * 1.3).round() as f32)
    }

    pub fn admonition(&self, admonition: Admonition) -> Hsla {
        let at = Admonition::ALL
            .iter()
            .position(|other| *other == admonition);
        self.admonitions[at.expect("all of them have a color")]
    }

    pub fn face(&self) -> Face {
        Face {
            kind: FaceKind::Text,
            is_bold: false,
            is_italic: false,
            size: self.size,
        }
    }

    pub fn look(&self) -> Look {
        Look {
            face: self.face(),
            color: self.text,
            strike: None,
            link: None,
            breaks_anywhere: false,
        }
    }

    pub fn code_face(&self) -> Face {
        Face {
            kind: FaceKind::Code,
            size: self.code_size,
            ..self.face()
        }
    }

    /// How large inline code is next to other text.
    pub fn code_scale(&self) -> f32 {
        self.code_size / self.size
    }

    /// The icon in the button that copies a block.
    pub fn glyph(&self) -> f32 {
        if self.density.is_narrow { 20. } else { 14. }
    }

    /// The button around it.
    pub fn button(&self) -> f32 {
        if self.density.is_narrow { 44. } else { 20. }
    }
}

/// How far the icon that copies a block is from the block's corner.
pub(crate) const GLYPH_INSET: f32 = 12.;
