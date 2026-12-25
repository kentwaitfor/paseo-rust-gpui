//! Writes a terminal down as output that brings a client to the same state.
//!
//! It follows xterm.js's `SerializeAddon` 0.14 and what Paseo adds to it, mistakes included, so
//! that clients get the same bytes from both daemons.

use std::fmt::Write;

use crate::cell::{Attributes, Color, Content, Rgb, Style};
use crate::engine::{Cursor, CursorShape, Engine, Lines, Modes, MouseEncoding, MouseTracking};
use crate::input_modes::InputModes;
use crate::size::Size;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub size: Size,
    /// How many lines the main screen has above it, also if fewer were asked for.
    pub history: usize,
    /// Output to write to a new terminal of the same size.
    pub output: String,
    /// What to write after it, for a client that follows the input modes by itself.
    pub preamble: String,
}

/// `history` limits how many lines above the screen are written down.
pub fn save(engine: &mut impl Engine, input: InputModes, history: Option<usize>) -> Saved {
    let mut output = String::new();
    // Both screens end with the style that is on now.
    let pen = engine.pen();
    let kept = engine.read_main(|lines| {
        write_lines(&mut output, &lines, history, &pen);
        lines.history()
    });
    if engine.is_alternate() {
        output.push_str("\x1b[?1049h\x1b[H");
        write_lines(&mut output, &engine.lines(), None, &pen);
    }
    write_modes(&mut output, engine.modes());
    write_cursor(&mut output, engine.cursor(), engine.size(), engine.modes());
    Saved {
        size: engine.size(),
        history: kept,
        output,
        preamble: input.preamble(),
    }
}

fn write_modes(output: &mut String, modes: Modes) {
    let mouse = match modes.mouse_tracking {
        None => "",
        Some(MouseTracking::Presses) => "\x1b[?9h",
        Some(MouseTracking::Clicks) => "\x1b[?1000h",
        Some(MouseTracking::Drags) => "\x1b[?1002h",
        Some(MouseTracking::Everything) => "\x1b[?1003h",
    };
    for (on, sequence) in [
        (modes.application_cursor_keys, "\x1b[?1h"),
        (modes.application_keypad, "\x1b[?66h"),
        (modes.bracketed_paste, "\x1b[?2004h"),
        (modes.insert, "\x1b[4h"),
        (modes.origin, "\x1b[?6h"),
        (modes.reverse_wraparound, "\x1b[?45h"),
        (modes.focus_events, "\x1b[?1004h"),
        (!modes.wraparound, "\x1b[?7l"),
        (true, mouse),
    ] {
        if on {
            output.push_str(sequence);
        }
    }
}

/// The part that Paseo adds to what the add-on writes.
fn write_cursor(output: &mut String, cursor: Cursor, size: Size, modes: Modes) {
    // A sequence cannot put the cursor behind the last column, where it waits to wrap.
    if cursor.column < usize::from(size.columns()) {
        push(
            output,
            format_args!("\x1b[{};{}H", cursor.row + 1, cursor.column + 1),
        );
    }
    output.push_str(match modes.mouse_encoding {
        MouseEncoding::Default => "",
        MouseEncoding::Sgr => "\x1b[?1006h",
        MouseEncoding::SgrPixels => "\x1b[?1016h",
    });
    output.push_str(if cursor.visible {
        "\x1b[?25h"
    } else {
        "\x1b[?25l"
    });
    if let Some(style) = cursor.style {
        let steady = match style.shape {
            CursorShape::Block => 2,
            CursorShape::Underline => 4,
            CursorShape::Bar => 6,
        };
        let code = steady - u8::from(style.blinking);
        push(output, format_args!("\x1b[{code} q"));
    }
}

fn push(output: &mut String, text: std::fmt::Arguments) {
    output
        .write_fmt(text)
        .expect("a string takes everything that is written to it");
}

/// A line and a column.
type Place = (usize, usize);

/// Writes one screen. Its state is what the client's terminal is at after the output so far.
struct Writer<'a, L> {
    lines: &'a L,
    /// The first line that is written.
    first: usize,
    style: Style,
    /// The cell that the style is from.
    style_from: Place,
    /// The background of the lines that the client's terminal adds at its bottom.
    below: Color,
    cursor: Place,
    /// The cursor after the last thing that shows.
    content: Place,
    /// Blank cells that are not written yet.
    blanks: usize,
}

fn write_lines(output: &mut String, lines: &impl Lines, history: Option<usize>, pen: &Style) {
    let above = history.map_or(lines.history(), |most| most.min(lines.history()));
    let first = lines.history() - above;
    let mut writer = Writer {
        lines,
        first,
        style: Style::default(),
        style_from: (0, 0),
        below: Color::Default,
        cursor: (first, 0),
        content: (first, 0),
        blanks: 0,
    };

    // Where each line ends in the output, without the step to the next one.
    let mut ends = Vec::with_capacity(lines.count() - first);
    for line in first..lines.count() {
        writer.write_line(output, line);
        ends.push(output.len());
        if line + 1 < lines.count() {
            writer.step_to_next(output, line);
        }
    }
    // Without history, blank lines at the end are left out.
    if above == 0 {
        output.truncate(ends[writer.content.0 - first]);
        writer.cursor = writer.content;
    }

    let (column, row) = lines.cursor();
    let line = lines.history() + row;
    move_by(output, line, writer.cursor.0, 'B', 'A');
    move_by(output, column, writer.cursor.1, 'C', 'D');
    if differs(pen, &writer.style) {
        write_change(output, &writer.style, pen);
    }
}

fn move_by(output: &mut String, to: usize, from: usize, forward: char, back: char) {
    if to > from {
        push(output, format_args!("\x1b[{}{forward}", to - from));
    } else if to < from {
        push(output, format_args!("\x1b[{}{back}", from - to));
    }
}

impl<L: Lines> Writer<'_, L> {
    fn write_line(&mut self, output: &mut String, line: usize) {
        self.blanks = 0;
        for column in 0..self.lines.columns() {
            let cell = self.lines.cell(line, column);
            if cell.content == Content::Rest {
                continue;
            }
            let blank = cell.content == Content::Blank;
            let style = cell.style;
            let changes = if blank {
                style.background != self.style.background
            } else {
                differs(&style, &self.style)
            };
            if changes {
                self.write_blanks(output);
                self.cursor = (line, column);
                self.content = self.cursor;
                output.push_str("\x1b[");
                write_codes(output, &self.style, &style);
                output.push('m');
                self.style = style;
                self.style_from = (line, column);
            }
            if blank {
                self.blanks += 1;
                continue;
            }
            self.write_blanks(output);
            self.lines.push_text(line, column, output);
            let width = if cell.content == Content::Wide { 2 } else { 1 };
            self.cursor = (line, column + width);
            self.content = self.cursor;
        }
        self.color_blanks(output);
    }

    /// Moves over the blank cells before something that shows.
    fn write_blanks(&mut self, output: &mut String) {
        if self.blanks > 0 {
            self.color_blanks(output);
            push(output, format_args!("\x1b[{}C", self.blanks));
            self.blanks = 0;
        }
    }

    fn color_blanks(&self, output: &mut String) {
        if self.blanks > 0 && self.style.background != self.below {
            push(output, format_args!("\x1b[{}X", self.blanks));
        }
    }

    fn step_to_next(&mut self, output: &mut String, line: usize) {
        if line - self.first >= self.lines.rows() {
            let (line, column) = self.style_from;
            self.below = self.background(line, column);
        }
        if !self.lines.continues(line + 1) {
            output.push_str("\r\n");
            self.cursor = (line + 1, 0);
            return;
        }
        if self.wraps_by_itself(line) {
            return;
        }
        // Forces the wrap with characters that are erased again.
        output.extend(std::iter::repeat_n('-', self.blanks + 1));
        output.push_str("\x1b[1D\x1b[1X");
        if self.blanks > 0 {
            let (blanks, written) = (self.blanks, self.lines.columns() - self.blanks);
            push(
                output,
                format_args!("\x1b[A\x1b[{written}C\x1b[{blanks}X\x1b[{written}D\x1b[B"),
            );
        }
        self.cursor = (line + 1, 0);
        self.content = self.cursor;
    }

    /// Whether the text of the next line will wrap when it is written after this one.
    fn wraps_by_itself(&self, line: usize) -> bool {
        let last = self.lines.columns() - 1;
        let shows = |column| self.lines.cell(line, column).content != Content::Blank;
        let next = self.background(line + 1, 0);
        let same_background = |column| self.background(line, column) == next;
        // Wide text leaves one cell free if it does not fit.
        let wide = self.lines.cell(line + 1, 0).content == Content::Wide;
        self.blanks <= usize::from(wide)
            && same_background(last)
            && (shows(last) || wide && shows(last - 1) && same_background(last - 1))
    }

    fn background(&self, line: usize, column: usize) -> Color {
        self.lines.cell(line, column).style.background
    }
}

/// The kind and the color of underlines are lost, as in the original.
fn differs(one: &Style, other: &Style) -> bool {
    one.foreground != other.foreground
        || one.background != other.background
        || one.underline.is_some() != other.underline.is_some()
        || one.attributes != other.attributes
}

fn write_change(output: &mut String, from: &Style, to: &Style) {
    output.push_str("\x1b[");
    write_codes(output, from, to);
    output.push('m');
}

/// The codes that lead from one style to another. 22 ends bold and dim alike, so a step from dim
/// to bold loses the bold. That is a mistake of the add-on.
fn write_codes(output: &mut String, from: &Style, to: &Style) {
    if !differs(to, from) {
        return;
    }
    if !differs(to, &Style::default()) {
        output.push('0');
        return;
    }
    let start = output.len();
    let mut code = |text: std::fmt::Arguments| {
        if output.len() > start {
            output.push(';');
        }
        push(output, text);
    };
    for (to, from, first) in [
        (to.foreground, from.foreground, 30),
        (to.background, from.background, 40),
    ] {
        if to == from {
            continue;
        }
        match to {
            Color::Default => code(format_args!("{}", first + 9)),
            Color::Basic(index) | Color::Palette(index) if index < 8 => {
                code(format_args!("{}", first + index));
            }
            Color::Basic(index) | Color::Palette(index) if index < 16 => {
                code(format_args!("{}", first + 60 + index - 8));
            }
            Color::Basic(index) | Color::Palette(index) => {
                code(format_args!("{};5;{index}", first + 8));
            }
            Color::Rgb(Rgb { red, green, blue }) => {
                code(format_args!("{};2;{red};{green};{blue}", first + 8));
            }
        }
    }
    let flags = |style: &Style| {
        let Attributes {
            bold,
            dim,
            italic,
            blink,
            inverse,
            invisible,
            strikethrough,
            overline,
        } = style.attributes;
        [
            (inverse, 7, 27),
            (bold, 1, 22),
            (style.underline.is_some(), 4, 24),
            (overline, 53, 55),
            (blink, 5, 25),
            (invisible, 8, 28),
            (italic, 3, 23),
            (dim, 2, 22),
            (strikethrough, 9, 29),
        ]
    };
    for ((to, on, off), (from, ..)) in flags(to).into_iter().zip(flags(from)) {
        if to != from {
            code(format_args!("{}", if to { on } else { off }));
        }
    }
}
