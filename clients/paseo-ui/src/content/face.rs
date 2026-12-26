//! The fonts of the content, measured as a browser does.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Font, FontId, FontStyle, FontWeight, LineLayout, Pixels, SharedString, TextRun,
    WindowTextSystem, black, px,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FaceKind {
    Text,
    Code,
}

/// A font of a certain size, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Face {
    pub kind: FaceKind,
    pub is_bold: bool,
    pub is_italic: bool,
    pub size: f32,
}

/// How far a font reaches above and below the line that its letters stand on.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Reach {
    pub above: f32,
    pub below: f32,
}

impl Reach {
    /// Adds what a line is higher than its font. Pixels that can't be halved go below.
    pub fn in_line(self, height: f32, scale: f32) -> Self {
        let extra = height - self.above - self.below;
        let above = (extra * scale / 2.).floor() / scale;
        Self {
            above: self.above + above,
            below: self.below + extra - above,
        }
    }

    pub fn max(self, other: Self) -> Self {
        Self {
            above: self.above.max(other.above),
            below: self.below.max(other.below),
        }
    }
}

pub(crate) struct Fonts<'a> {
    pub system: &'a Rc<WindowTextSystem>,
    pub ui: &'a SharedString,
    pub mono: &'a SharedString,
    /// Pixels to a point.
    pub scale: f32,
}

impl Fonts<'_> {
    pub fn font(&self, face: Face) -> Font {
        let mut font = gpui::font(match face.kind {
            FaceKind::Text => self.ui.clone(),
            FaceKind::Code => self.mono.clone(),
        });
        if face.is_bold {
            font.weight = FontWeight::BOLD;
        }
        if face.is_italic {
            font.style = FontStyle::Italic;
        }
        font
    }

    pub fn shape(&self, text: &str, face: Face) -> Arc<LineLayout> {
        let run = TextRun {
            len: text.len(),
            font: self.font(face),
            color: black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        self.system
            .layout_line(SharedString::new(text), px(face.size), &[run], None)
    }

    /// A tab that starts so far from the start of its line. It ends where eight more letters would, or sixteen.
    pub fn tab(&self, x: f32, face: Face) -> Arc<LineLayout> {
        let space = self.shape(" ", face);
        let width = f32::from(space.width);
        let mut tab = 8. * width - x % (8. * width);
        if tab < width / 2. {
            tab += 8. * width;
        }
        Arc::new(LineLayout {
            font_size: space.font_size,
            width: px(tab),
            ascent: space.ascent,
            descent: space.descent,
            runs: Vec::new(),
            len: 1,
        })
    }

    pub fn reach(&self, face: Face) -> Reach {
        self.reach_of(self.id(face), face.size)
    }

    /// Where the letters of a row are, from its top, and how high they are.
    pub fn letters(&self, face: Face, row: f32) -> (f32, f32) {
        let reach = self.reach(face);
        let above = reach.in_line(row, self.scale).above;
        (above - reach.above, reach.above + reach.below)
    }

    pub fn reach_of(&self, id: FontId, size: f32) -> Reach {
        let size = px(size);
        let above = f32::from(self.system.ascent(id, size)) * self.scale;
        let below = f32::from(self.system.descent(id, size)).abs() * self.scale;
        self.rounded(above / self.scale, below / self.scale)
    }

    /// What a browser makes of what a font says about itself.
    pub fn rounded(&self, above: f32, below: f32) -> Reach {
        let (above, below) = (above * self.scale, below * self.scale);
        let (mut round_above, mut round_below) = (above.round(), below.round());
        // Chromium does this only here, so that nothing is cut off below.
        if cfg!(target_os = "linux") && round_below < below && round_above >= 1. {
            round_above -= 1.;
            round_below += 1.;
        }
        Reach {
            above: round_above / self.scale,
            below: round_below / self.scale,
        }
    }

    /// How far below the middle of a line letters stand, if what "Mg" fills is centered.
    pub fn below_middle(&self, face: Face) -> f32 {
        let (font, size) = (self.id(face), px(face.size));
        // GPUI tells only on a Mac how far a letter reaches down. For the others, that is close to what the font says.
        let below = if cfg!(any(target_os = "macos", target_os = "ios")) {
            let bounds = self.system.typographic_bounds(font, size, 'g');
            bounds.map_or(px(0.), |bounds| -bounds.origin.y)
        } else {
            self.system.descent(font, size).abs()
        };
        let above = told_or(self.system.cap_height(font, size), size * CAP_HEIGHT);
        f32::from(above - below) / 2.
    }

    pub fn x_height(&self, face: Face) -> f32 {
        let size = px(face.size);
        let told = self.system.x_height(self.id(face), size);
        f32::from(told_or(told, size * X_HEIGHT))
    }

    fn id(&self, face: Face) -> FontId {
        self.system.resolve_font(&self.font(face))
    }
}

/// How high an "M" and an "x" are in most fonts, for one that says nothing about it, such as DejaVu Sans. A browser
/// measures the letters then.
const CAP_HEIGHT: f32 = 0.72;
const X_HEIGHT: f32 = 0.54;

fn told_or(told: Pixels, usual: Pixels) -> Pixels {
    if told > px(0.) { told } else { usual }
}
