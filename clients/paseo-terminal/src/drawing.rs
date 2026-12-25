//! What to draw for a screen, and where. Written after the WebGL renderer of xterm.js, which draws
//! the terminals of Paseo on a computer. All places and sizes are in pixels of the display.

use std::ops::Range;

use crate::colors::{Look, Palette, look, look_under_cursor};
use crate::drawn::{self, Phase};
use crate::screen::{Cell, Cursor, CursorShape, Rgb, Screen, Text, Underline, Width};

/// How large a cell is. Its sides have no parts of pixels, so that letters are sharp and
/// backgrounds touch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellSize {
    pub width: u32,
    pub height: u32,
    /// From the top of a cell down to the line on which letters stand.
    pub baseline: u32,
    /// In points.
    pub font_size: f32,
    /// How many pixels there are to a point.
    pub scale: f32,
}

/// What a font says about its letters, in points for a certain size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontSize {
    pub size: f32,
    /// The width of a W.
    pub advance: f32,
    pub ascent: f32,
    pub descent: f32,
}

impl CellSize {
    /// `None` if the font has no size.
    pub fn of(font: FontSize, scale: f32) -> Option<Self> {
        // A browser rounds both to whole points.
        let height = (font.ascent.round() + font.descent.round()) * scale;
        let (width, height) = ((font.advance * scale).floor(), height.ceil());
        if !(width >= 1. && height >= 1.) {
            return None;
        }
        // Letters are drawn with a font for this many pixels, and it is rounded again.
        let descent = (font.descent * scale).round();
        Some(Self {
            width: width as u32,
            height: height as u32,
            baseline: (height - descent).max(0.) as u32,
            font_size: font.size,
            scale,
        })
    }

    /// In points.
    pub fn in_points(&self) -> (f32, f32) {
        let points = |pixels: u32| pixels as f32 / self.scale;
        (points(self.width), points(self.height))
    }

    /// How thick a line is that is one `part` of the font size.
    fn line(&self, part: f32) -> u32 {
        ((self.font_size * self.scale / part) as u32).max(1)
    }
}

/// What the person sees of a terminal besides its text.
#[derive(Debug, Clone, Default)]
pub struct Situation {
    /// The terminal gets what is typed.
    pub focused: bool,
    /// A blinking cursor is just out of sight.
    pub cursor_out: bool,
    /// The selected columns of each row in view. Rows after the last one have none.
    pub selected: Vec<Range<usize>>,
    /// The columns of the link under the mouse, in the same way.
    pub link: Vec<Range<usize>>,
}

/// What to draw, in this order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub backgrounds: Vec<Area>,
    pub under_text: Vec<Area>,
    /// One wave in each, from [`drawn::wave`].
    pub waves: Vec<Area>,
    pub gaps: Vec<Gap>,
    pub texts: Vec<Letters>,
    pub drawn: Vec<Drawn>,
    pub over_text: Vec<Area>,
    pub cursor: Vec<Area>,
    pub link: Vec<Area>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub color: Ink,
}

/// A color, and how much of it covers what is below.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub color: Rgb,
    pub alpha: f32,
}

/// Keeps an underline away from a letter that goes below it: around the letter, but only inside the
/// area, the background shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Gap {
    pub area: Area,
    /// With the color of the background.
    pub letter: Letters,
    /// How far the letter is from the line.
    pub width: f32,
}

/// Letters of one look. Each of them starts at its own cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Letters {
    pub row: usize,
    pub column: usize,
    /// More than one only if every character has one cell.
    pub text: String,
    pub cells: usize,
    pub bold: bool,
    pub italic: bool,
    pub ink: Ink,
}

impl Letters {
    /// The character, if it has to fit into its cell and may get smaller for that.
    pub fn has_to_fit(&self) -> Option<char> {
        let mut all = self.text.chars();
        let (one, None) = (all.next()?, all.next()) else {
            return None;
        };
        let stays = matches!(one,
            '\0'..='\u{ff}'
            // Emoji, as xterm.js knows them.
            | '\u{1f600}'..='\u{1f64f}'
            | '\u{1f300}'..='\u{1f5ff}'
            | '\u{1f680}'..='\u{1f6ff}'
            | '\u{2600}'..='\u{27bf}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{1f900}'..='\u{1f9ff}'
            | '\u{1f1e6}'..='\u{1f1ff}'
            // The symbols of prompts.
            | '\u{e000}'..='\u{f8ff}');
        (self.cells == 1 && !stays).then_some(one)
    }

    /// How small a character gets that is this wide, in pixels. 1 leaves it as it is.
    pub fn shrinks_to(width: f32, cell: &CellSize) -> f32 {
        const TOO_WIDE: f32 = 1.5;
        if width.ceil() <= (cell.width as f32 * TOO_WIDE).ceil() {
            return 1.;
        }
        // A pixel stays free, which makes it easier to read.
        (cell.width as f32 - 1.) / width
    }
}

/// A character that the terminal draws itself, in one cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawn {
    pub row: usize,
    pub column: usize,
    pub character: char,
    pub phase: Phase,
    pub ink: Ink,
}

/// `palette.background` is expected behind everything.
pub fn draw(screen: &Screen, palette: &Palette, cell: &CellSize, situation: &Situation) -> Frame {
    let mut frame = Frame::default();
    let cursor = screen
        .cursor
        .filter(|_| !situation.cursor_out)
        .and_then(|cursor| CursorPlace::of(cursor, screen, situation.focused));
    for (row, line) in screen.rows.iter().enumerate() {
        let selected = situation.selected.get(row).cloned().unwrap_or(0..0);
        let mut background: Option<(usize, Rgb)> = None;
        for (column, at) in line.cells.iter().enumerate() {
            let under_cursor = cursor.is_some_and(|cursor| cursor.covers(row, column));
            let look = if under_cursor {
                look_under_cursor(palette)
            } else {
                let selected = selected.contains(&column);
                look(&at.style, at.text.first(), selected, palette)
            };
            if background.map(|(_, color)| color) != look.background {
                frame.fill(row, background, column, cell);
                background = look.background.map(|color| (column, color));
            }
            let on = On { screen, palette };
            frame.place(Place { row, column, cell }, at, look, under_cursor, on);
        }
        frame.fill(row, background, line.cells.len(), cell);
    }
    if let Some(cursor) = cursor {
        frame.cursor = cursor.areas(palette.cursor, cell);
    }
    for (row, columns) in situation.link.iter().enumerate() {
        frame.link(row, columns, palette.foreground, cell);
    }
    frame
}

#[derive(Clone, Copy)]
struct Place<'a> {
    row: usize,
    column: usize,
    cell: &'a CellSize,
}

#[derive(Clone, Copy)]
struct On<'a> {
    screen: &'a Screen,
    palette: &'a Palette,
}

/// Most letters stand on the line, and there the underline needs no gap.
fn may_go_below(letter: char) -> bool {
    !letter.is_ascii_alphanumeric() && letter != ' '
        || matches!(letter, 'g' | 'j' | 'p' | 'q' | 'y' | 'Q')
}

impl Place<'_> {
    fn x(&self) -> i32 {
        (self.column * self.cell.width as usize) as i32
    }

    fn y(&self) -> i32 {
        (self.row * self.cell.height as usize) as i32
    }
}

impl Frame {
    /// A line of one point, a pixel above the end of the row.
    fn link(&mut self, row: usize, columns: &Range<usize>, color: Rgb, cell: &CellSize) {
        if columns.is_empty() {
            return;
        }
        let place = Place {
            row,
            column: columns.start,
            cell,
        };
        let height = (cell.scale.round() as u32).max(1);
        self.link.push(Area {
            x: place.x(),
            y: place.y() + cell.height as i32 - height as i32 - 1,
            width: columns.len() as u32 * cell.width,
            height,
            color: Ink { color, alpha: 1. },
        });
    }

    fn fill(&mut self, row: usize, started: Option<(usize, Rgb)>, end: usize, cell: &CellSize) {
        if let Some((column, color)) = started {
            let place = Place { row, column, cell };
            self.backgrounds.push(Area {
                x: place.x(),
                y: place.y(),
                width: (end - column) as u32 * cell.width,
                height: cell.height,
                color: Ink { color, alpha: 1. },
            });
        }
    }

    fn place(&mut self, at: Place, cell: &Cell, look: Look, plain: bool, on: On) {
        let On { screen, palette } = on;
        let style = &cell.style;
        // Nothing is drawn for a place where nothing was written, not even a line.
        let Some(first) = cell.text.first() else {
            return;
        };
        if cell.width == Width::Rest || style.hidden && !plain {
            return;
        }
        let ink = Ink {
            color: look.text,
            alpha: if look.dim { 0.5 } else { 1. },
        };
        let one = matches!(cell.text, Text::One(_));
        let drawn = one
            .then(|| drawn::form(first, screen.above + at.row, at.column, at.cell))
            .flatten();
        if !plain {
            let color = look.underline.map_or(ink, |color| Ink { color, alpha: 1. });
            if let Some(line) = style.underline {
                self.underline(at, line, cell.width.cells(), color);
                if drawn.is_none() && at.cell.font_size >= 12. && may_go_below(first) {
                    let color = look.background.unwrap_or(palette.background);
                    self.gap(at, line, cell, color);
                }
            }
            if style.overline {
                self.overline(at, cell.width.cells(), ink);
            }
            if style.strikethrough {
                self.strike(at, cell.width.cells(), ink, style.overline);
            }
        }
        if let Some(phase) = drawn {
            self.drawn.push(Drawn {
                row: at.row,
                column: at.column,
                character: first,
                phase,
                ink,
            });
            return;
        }
        let (bold, italic) = (style.bold && !plain, style.italic && !plain);
        let joins = one && first.is_ascii();
        if let Some(last) = self.texts.last_mut()
            && joins
            && last.text.is_ascii()
            && (last.row, last.column + last.cells) == (at.row, at.column)
            && (last.bold, last.italic, last.ink) == (bold, italic, ink)
        {
            last.text.push(first);
            last.cells += 1;
            return;
        }
        if first == ' ' && one {
            return;
        }
        let mut text = String::new();
        cell.text.push_to(&mut text);
        self.texts.push(Letters {
            row: at.row,
            column: at.column,
            text,
            cells: cell.width.cells(),
            bold,
            italic,
            ink,
        });
    }

    fn underline(&mut self, at: Place, line: Underline, cells: usize, ink: Ink) {
        let (size, thick) = (at.cell, at.cell.line(15.));
        let top = at.y() + (size.height - thick.div_ceil(2)) as i32;
        let straight = |x: i32, y: i32, width: u32| Area {
            x,
            y,
            width,
            height: thick,
            color: ink,
        };
        for at in (0..cells).map(|more| Place {
            column: at.column + more,
            ..at
        }) {
            let (x, width) = (at.x(), size.width);
            match line {
                Underline::Single => self.under_text.push(straight(x, top, width)),
                Underline::Double => {
                    self.under_text.push(straight(x, top, width));
                    self.under_text
                        .push(straight(x, top + 2 * thick as i32, width));
                }
                // It starts a little above the end of the cell.
                Underline::Curly => self.waves.push(Area {
                    x,
                    y: at.y() + size.height as i32 - 3,
                    width,
                    height: (3. * size.scale).round() as u32,
                    color: ink,
                }),
                // The dots go on from cell to cell.
                Underline::Dotted => {
                    let thick = thick as i32;
                    let mut dot = x - x.rem_euclid(2 * thick);
                    while dot < x + width as i32 {
                        let (from, to) = (dot.max(x), (dot + thick).min(x + width as i32));
                        if from < to {
                            self.under_text
                                .push(straight(from, top, (to - from) as u32));
                        }
                        dot += 2 * thick;
                    }
                }
                Underline::Dashed => {
                    let (dash, gap) = (width * 6 / 10, width * 3 / 10);
                    self.under_text.push(straight(x, top, dash));
                    let next = dash + gap;
                    self.under_text
                        .push(straight(x + next as i32, top, width - next));
                }
            }
        }
    }

    fn gap(&mut self, at: Place, line: Underline, cell: &Cell, color: Rgb) {
        let thick = at.cell.line(15.);
        let bottom = at.y() + at.cell.height as i32;
        let (top, height) = match line {
            Underline::Curly => (bottom - 3, (3. * at.cell.scale).round() as u32),
            _ => (bottom - (thick % 2) as i32, 2 * thick),
        };
        let above = thick.div_ceil(2);
        let ink = Ink { color, alpha: 1. };
        let mut text = String::new();
        cell.text.push_to(&mut text);
        self.gaps.push(Gap {
            area: Area {
                x: at.x(),
                y: top - above as i32,
                width: cell.width.cells() as u32 * at.cell.width,
                height: height + above,
                color: ink,
            },
            letter: Letters {
                row: at.row,
                column: at.column,
                text,
                cells: cell.width.cells(),
                bold: cell.style.bold,
                italic: cell.style.italic,
                ink,
            },
            width: at.cell.scale * 1.5,
        });
    }

    fn overline(&mut self, at: Place, cells: usize, ink: Ink) {
        let thick = at.cell.line(15.);
        self.under_text.push(Area {
            x: at.x(),
            y: at.y() - (thick / 2) as i32,
            width: cells as u32 * at.cell.width,
            height: thick,
            color: ink,
        });
    }

    fn strike(&mut self, at: Place, cells: usize, ink: Ink, overlined: bool) {
        let size = at.cell;
        let thick = size.line(10.);
        // xterm.js shifts it by half a pixel if the line drawn before was an odd number of pixels.
        let before = if overlined { size.line(15.) } else { 1 };
        let middle = (size.height / 2) as f32 - if before % 2 == 1 { 0.5 } else { 0. };
        let top = middle - thick as f32 / 2.;
        let part = top.fract().abs();
        let mut row = |y: f32, height: u32, alpha: f32| {
            self.over_text.push(Area {
                x: at.x(),
                y: at.y() + y as i32,
                width: cells as u32 * size.width,
                height,
                color: Ink {
                    alpha: ink.alpha * alpha,
                    ..ink
                },
            });
        };
        if part == 0. {
            row(top, thick, 1.);
        } else {
            // Between two pixels, both get half of it.
            row(top.floor(), 1, 0.5);
            if thick > 1 {
                row(top.floor() + 1., thick - 1, 1.);
            }
            row(top.floor() + thick as f32, 1, 0.5);
        }
    }
}

#[derive(Clone, Copy)]
struct CursorPlace {
    row: usize,
    column: usize,
    cells: usize,
    /// `None` is an outline, for a terminal without the focus.
    shape: Option<CursorShape>,
}

impl CursorPlace {
    fn of(cursor: Cursor, screen: &Screen, focused: bool) -> Option<Self> {
        let cells = &screen.rows.get(cursor.row)?.cells;
        let column = cursor.column.min(cells.len().checked_sub(1)?);
        Some(Self {
            row: cursor.row,
            column,
            cells: cells[column].width.cells(),
            // Paseo asks for a bar.
            shape: focused.then(|| cursor.shape.unwrap_or(CursorShape::Bar)),
        })
    }

    /// Whether it changes the colors of this cell.
    fn covers(self, row: usize, column: usize) -> bool {
        self.shape == Some(CursorShape::Block)
            && row == self.row
            && (self.column..self.column + self.cells).contains(&column)
    }

    fn areas(self, color: Rgb, cell: &CellSize) -> Vec<Area> {
        let place = Place {
            row: self.row,
            column: self.column,
            cell,
        };
        let (x, y) = (place.x(), place.y());
        let (width, height) = (self.cells as u32 * cell.width, cell.height);
        let thin = (cell.scale.round() as u32).max(1);
        let area = |x: i32, y: i32, width: u32, height: u32| Area {
            x,
            y,
            width,
            height,
            color: Ink { color, alpha: 1. },
        };
        let left = area(x, y, thin, height);
        let bottom = area(x, y + (height - thin.min(height)) as i32, width, thin);
        match self.shape {
            Some(CursorShape::Block) => vec![],
            Some(CursorShape::Bar) => vec![left],
            Some(CursorShape::Underline) => vec![bottom],
            None => vec![
                left,
                bottom,
                area(x, y, width, thin),
                area(x + width as i32 - thin as i32, y, thin, height),
            ],
        }
    }
}
