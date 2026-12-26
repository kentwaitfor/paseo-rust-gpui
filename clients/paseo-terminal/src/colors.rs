//! Which colors a cell has when it is drawn. Written after the `CellColorResolver` and
//! `TextureAtlas` of xterm.js, with the options that Paseo gives them.

use crate::screen::{Color, Rgb, Style};

/// The colors of a theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    /// Text under a block cursor.
    pub cursor_text: Rgb,
    /// Behind selected text, already blended with the background.
    pub selection: Rgb,
    pub selected_text: Option<Rgb>,
    /// Instead of all this, a color that lies over whatever a selected cell has, and how much of 255
    /// it covers.
    over: Option<(Rgb, u8)>,
    numbered: Box<[Rgb; 256]>,
}

/// What a theme says about the selection: a color, and how much of it covers the background.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selection {
    pub color: Rgb,
    pub alpha: f32,
    pub text: Option<Rgb>,
}

impl Palette {
    /// `named` has the colors from black to bright white. The other 240 are the same in each theme.
    pub fn new(
        foreground: Rgb,
        background: Rgb,
        cursor: Rgb,
        cursor_text: Rgb,
        selection: Selection,
        named: [Rgb; 16],
    ) -> Self {
        const STEPS: [u8; 6] = [0, 0x5f, 0x87, 0xaf, 0xd7, 0xff];
        let numbered = std::array::from_fn(|at| match at {
            0..16 => named[at],
            16..232 => {
                let at = at - 16;
                Rgb(STEPS[at / 36], STEPS[at / 6 % 6], STEPS[at % 6])
            }
            _ => {
                let gray = (8 + (at - 232) * 10) as u8;
                Rgb(gray, gray, gray)
            }
        });
        Self {
            foreground,
            background,
            cursor,
            cursor_text,
            // Its transparency has 8 bits as well.
            selection: blend(
                background,
                selection.color,
                (selection.alpha * 255.).round() / 255.,
            ),
            selected_text: selection.text,
            over: None,
            numbered: Box::new(numbered),
        }
    }

    /// A selected cell keeps its colors, below this one. So it is in Paseo's app for phones.
    #[must_use]
    pub fn with_selection_over(mut self, color: Rgb, alpha: u8) -> Self {
        self.over = Some((color, alpha));
        self
    }

    pub fn numbered(&self, number: u8) -> Rgb {
        self.numbered[usize::from(number)]
    }

    /// Bold text gets the bright one of the first eight colors.
    fn of_text(&self, color: Color, bold: bool, default: Rgb) -> Rgb {
        match color {
            Color::Default => default,
            Color::Palette(number @ 0..8) if bold => self.numbered(number + 8),
            Color::Palette(number) => self.numbered(number),
            Color::Rgb(color) => color,
        }
    }

    fn of_background(&self, color: Color, default: Rgb) -> Rgb {
        self.of_text(color, false, default)
    }
}

/// The colors to draw a cell with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// `None` if the background of the terminal shows.
    pub background: Option<Rgb>,
    pub text: Rgb,
    /// Then the text is half transparent.
    pub dim: bool,
    /// Its own color, if it has one.
    pub underline: Option<Rgb>,
}

/// `first` is the first character of the cell.
pub fn look(style: &Style, first: Option<char>, selected: bool, palette: &Palette) -> Look {
    let inverse = style.inverse;
    let (behind, front) = if inverse {
        (style.foreground, style.background)
    } else {
        (style.background, style.foreground)
    };
    let (mut background, text) = if inverse {
        (
            Some(palette.of_background(behind, palette.foreground)),
            palette.of_text(front, style.bold, palette.background),
        )
    } else {
        (
            (behind != Color::Default).then(|| palette.of_background(behind, palette.background)),
            palette.of_text(front, style.bold, palette.foreground),
        )
    };
    let mut look = Look {
        background,
        text,
        dim: style.dim,
        underline: style
            .underline_color
            .map(|color| palette.of_text(color, style.bold, text)),
    };
    if selected && let Some((color, alpha)) = palette.over {
        let below = background.unwrap_or(palette.background);
        look.background = Some(blend(below, color, f32::from(alpha) / 255.));
    } else if selected {
        background = Some(match background {
            Some(own) => half(own, palette.selection),
            None => palette.selection,
        });
        look.background = background;
        look.dim = false;
        if let Some(text) = palette.selected_text {
            look.text = text;
        }
        // These fill their cell, so they are colored like a background.
        if first.is_some_and(fills_its_cell) {
            look.text = if inverse && front == Color::Default {
                palette.selection
            } else {
                half(
                    palette.of_background(front, palette.foreground),
                    palette.selection,
                )
            };
        }
    }
    look
}

/// A block cursor hides the style of what it is on.
pub fn look_under_cursor(palette: &Palette) -> Look {
    Look {
        background: Some(palette.cursor),
        text: palette.cursor_text,
        dim: false,
        underline: None,
    }
}

/// Lines, blocks and the arrows of prompts.
fn fills_its_cell(character: char) -> bool {
    matches!(character, '\u{2500}'..='\u{259f}' | '\u{e0a4}'..='\u{e0d6}')
}

/// Mixes with 0x80 of 0xff, as xterm.js writes a half.
fn half(below: Rgb, above: Rgb) -> Rgb {
    blend(below, above, 128. / 255.)
}

fn blend(below: Rgb, above: Rgb, alpha: f32) -> Rgb {
    let mix = |below: u8, above: u8| {
        let change = (f64::from(above) - f64::from(below)) * f64::from(alpha);
        // JavaScript rounds halves up.
        (f64::from(below) + (change + 0.5).floor()) as u8
    };
    Rgb(
        mix(below.0, above.0),
        mix(below.1, above.1),
        mix(below.2, above.2),
    )
}
