//! The adapter for rio-vt, which is part of the terminal Rio.
//!
//! rio-vt reads the output and keeps the cells. Where it does something else than xterm.js, this
//! module does it on rio-vt's cells instead. `compare/fuzz.mjs` finds differences. These are known:
//!
//! - After a terminal gets narrower while a full-screen program runs, xterm.js keeps the cells
//!   beyond its edge. They show again when it grows, and a save writes them down.
//! - After a terminal gets lower, xterm.js can keep some history for the next full-screen program.
//! - A cell takes 64 marks. xterm.js has no limit.
//! - National character sets, such as `ESC ( A`, do nothing.
//! - Underlines, if a program restores a cursor that it had not saved, or had saved with another.

mod characters;
mod clusters;
mod resizing;
mod sequences;
mod tab_stops;
mod terminal;

use rio_vt::config::colors::AnsiColor;
use rio_vt::crosswords::Mode;
use rio_vt::crosswords::grid::{Dimensions, Grid};
use rio_vt::crosswords::pos::{Column, Line, Pos};
use rio_vt::crosswords::square::{Square, Wide};
use rio_vt::crosswords::style::{Style as RioStyle, StyleFlags, UnderlineKind};
use rio_vt::performer::handler::{Handler, Processor};

use crate::cell::{Attributes, Cell, Color, Content, Rgb, Style, Underline};
use crate::engine::{Cursor, Engine, Lines, Modes, MouseEncoding, MouseTracking, Question, Signal};
use crate::size::Size;
use sequences::{Finder, Found};
use terminal::Terminal;

/// A bit that rio-vt's styles leave free. rio-vt has no overline.
const OVERLINE: StyleFlags = StyleFlags::from_bits_retain(1 << 15);

pub struct Rio {
    terminal: Terminal,
    parser: Processor,
    finder: Finder,
    /// The start of a character that the last piece of output cut. rio-vt can lose the character
    /// after such a one, so it only gets whole ones.
    cut: Vec<u8>,
}

impl std::fmt::Debug for Rio {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter
            .debug_struct("Rio")
            .field("size", &self.size())
            .field("cursor", &self.cursor())
            .finish_non_exhaustive()
    }
}

impl Rio {
    /// Writes output that does not end within a character.
    fn write_whole(&mut self, output: &[u8]) {
        let mut rest = output;
        for (at, found) in self.finder.find(output) {
            let read = output.len() - rest.len();
            let (before, after) = rest.split_at(at - read);
            self.parser.advance(&mut self.terminal, before);
            rest = after;
            self.act_on(found, &mut rest);
        }
        self.parser.advance(&mut self.terminal, rest);
    }

    fn act_on(&mut self, found: Found, rest: &mut &[u8]) {
        let terminal = &mut self.terminal;
        match found {
            Found::CursorQuestion => terminal.ask_for_cursor(true),
            Found::SchemeQuestion => terminal.signal(Signal::Question(Question::Scheme)),
            Found::Shell(message) => terminal.signal(Signal::Shell(message)),
            Found::Overline(on) => terminal.set_overline(on),
            Found::Index => terminal.index(),
            Found::NextLine => {
                terminal.carriage_return();
                terminal.index();
            }
            Found::TabStop => terminal.set_horizontal_tabstop(),
            Found::SoftReset => terminal.soft_reset(),
            Found::IndexNext => terminal.index_next(),
            Found::RepeatNext => {
                let (last, after) = rest.split_at(1);
                terminal.repeat_text(|terminal| self.parser.advance(terminal, last));
                *rest = after;
            }
        }
    }
}

impl Engine for Rio {
    type Lines<'a> = RioLines<'a>;

    fn new(size: Size, history: usize) -> Self {
        Self {
            terminal: Terminal::new(size, history),
            parser: Processor::default(),
            finder: Finder::default(),
            cut: vec![],
        }
    }

    fn write(&mut self, output: &[u8]) -> Vec<Signal> {
        self.terminal.start_output();
        if self.cut.is_empty() {
            let (whole, cut) = output.split_at(output.len() - cut_character(output));
            self.cut.extend(cut);
            self.write_whole(whole);
        } else {
            let mut joined = std::mem::take(&mut self.cut);
            joined.extend(output);
            self.cut = joined.split_off(joined.len() - cut_character(&joined));
            self.write_whole(&joined);
        }
        self.terminal.take_signals()
    }

    fn resize(&mut self, size: Size) {
        self.terminal.resize(size);
    }

    fn size(&self) -> Size {
        // Both fit, because they came from a `Size`.
        let grid = self.terminal.grid();
        Size::new(grid.columns() as u16, grid.screen_lines() as u16)
    }

    fn cursor(&self) -> Cursor {
        let (column, row) = place_of_cursor(self.terminal.grid());
        Cursor {
            column,
            row,
            visible: self.terminal.mode().contains(Mode::SHOW_CURSOR),
            style: self.terminal.cursor_style(),
        }
    }

    fn modes(&self) -> Modes {
        let mode = self.terminal.mode();
        let mouse_tracking = [
            (Mode::MOUSE_REPORT_X10, MouseTracking::Presses),
            (Mode::MOUSE_REPORT_CLICK, MouseTracking::Clicks),
            (Mode::MOUSE_DRAG, MouseTracking::Drags),
            (Mode::MOUSE_MOTION, MouseTracking::Everything),
        ]
        .into_iter()
        .find_map(|(flag, tracking)| mode.contains(flag).then_some(tracking));
        Modes {
            application_cursor_keys: mode.contains(Mode::APP_CURSOR),
            application_keypad: mode.contains(Mode::APP_KEYPAD),
            bracketed_paste: mode.contains(Mode::BRACKETED_PASTE),
            insert: mode.contains(Mode::INSERT),
            origin: mode.contains(Mode::ORIGIN),
            reverse_wraparound: self.terminal.wraps_backwards(),
            focus_events: mode.contains(Mode::FOCUS_IN_OUT),
            wraparound: mode.contains(Mode::LINE_WRAP),
            mouse_tracking,
            mouse_encoding: match mode.contains(Mode::SGR_MOUSE) {
                false => MouseEncoding::Default,
                true if self.terminal.reports_pixels() => MouseEncoding::SgrPixels,
                true => MouseEncoding::Sgr,
            },
            synchronized: mode.contains(Mode::SYNC_UPDATE),
        }
    }

    fn lost_lines(&self) -> u64 {
        self.terminal.lost_lines()
    }

    fn resets(&self) -> u64 {
        self.terminal.resets()
    }

    fn pen(&self) -> Style {
        let grid = self.terminal.grid();
        with_link(
            style(&grid.template_style()),
            is_linked(grid, grid.cursor.template),
        )
    }

    fn is_alternate(&self) -> bool {
        self.terminal.is_alternate()
    }

    fn lines(&self) -> RioLines<'_> {
        RioLines {
            grid: self.terminal.grid(),
            first_continues: self.terminal.first_continues(),
        }
    }

    fn read_main<R>(&mut self, read: impl FnOnce(RioLines<'_>) -> R) -> R {
        let first_continues = self.terminal.first_of_main_continues();
        self.terminal.on_main(|grid| {
            read(RioLines {
                grid,
                first_continues,
            })
        })
    }
}

/// How many bytes at the end are the start of a character that is not complete.
fn cut_character(output: &[u8]) -> usize {
    (1..=output.len().min(3))
        .find(|&length| output[output.len() - length] >= 0xc0)
        .filter(|&length| {
            let end = std::str::from_utf8(&output[output.len() - length..]);
            end.is_err_and(|error| error.error_len().is_none())
        })
        .unwrap_or(0)
}

/// The lines of one of rio-vt's grids.
#[derive(Clone, Copy)]
pub struct RioLines<'a> {
    grid: &'a Grid<Square>,
    /// rio-vt marks a line that runs on, not the one that continues it. The oldest line has none
    /// above it to carry the mark.
    first_continues: bool,
}

impl RioLines<'_> {
    fn square(&self, line: usize, column: usize) -> Square {
        self.grid[self.row(line)][Column(column)]
    }

    /// rio-vt counts from the top of the screen, and the history has negative numbers.
    fn row(&self, line: usize) -> Line {
        Line(line as i32 - self.grid.history_size() as i32)
    }
}

impl Lines for RioLines<'_> {
    fn columns(&self) -> usize {
        self.grid.columns()
    }

    fn rows(&self) -> usize {
        self.grid.screen_lines()
    }

    fn history(&self) -> usize {
        self.grid.history_size()
    }

    fn cursor(&self) -> (usize, usize) {
        place_of_cursor(self.grid)
    }

    fn continues(&self, line: usize) -> bool {
        match line.checked_sub(1) {
            None => self.first_continues,
            Some(above) => self.square(above, self.columns() - 1).wrapline(),
        }
    }

    fn cell(&self, line: usize, column: usize) -> Cell {
        let square = self.square(line, column);
        let linked = is_linked(self.grid, square);
        Cell {
            content: content(square),
            style: with_link(style(&self.grid.style_of(&square)), linked),
            linked,
        }
    }

    fn push_text(&self, line: usize, column: usize, text: &mut String) {
        if matches!(
            content(self.square(line, column)),
            Content::Narrow | Content::Wide
        ) {
            text.extend(
                self.grid
                    .cell_text(Pos::new(self.row(line), Column(column))),
            );
        }
    }

    fn link(&self, line: usize, column: usize) -> Option<&str> {
        let id = self.square(line, column).extras_id_checked()?;
        let link = self.grid.extras_table.get(id)?.hyperlink.as_ref()?;
        Some(link.uri())
    }
}

/// The column is one past the last while the next text has to wrap.
fn place_of_cursor(grid: &Grid<Square>) -> (usize, usize) {
    let cursor = &grid.cursor;
    let column = cursor.pos.col.0 + usize::from(cursor.should_wrap);
    (column, cursor.pos.row.0 as usize)
}

fn content(square: Square) -> Content {
    match square.wide() {
        _ if square.is_bg_only() => Content::Blank,
        Wide::Spacer => Content::Rest,
        // The gap before a wide character that did not fit.
        Wide::LeadingSpacer => Content::Blank,
        _ if square.c() == '\0' => Content::Blank,
        Wide::Wide => Content::Wide,
        Wide::Narrow => Content::Narrow,
    }
}

fn is_linked(grid: &Grid<Square>, square: Square) -> bool {
    square
        .extras_id_checked()
        .and_then(|id| grid.extras_table.get(id))
        .is_some_and(|extras| extras.hyperlink.is_some())
}

fn with_link(mut style: Style, linked: bool) -> Style {
    if linked {
        style.underline = Some(Underline::Dashed);
    }
    style
}

fn color(color: AnsiColor) -> Color {
    match color {
        AnsiColor::Named(name) if (name as u16) < 16 => Color::Basic(name as u8),
        AnsiColor::Named(_) => Color::Default,
        AnsiColor::Indexed(index) => Color::Palette(index),
        AnsiColor::Spec(rgb) => Color::Rgb(Rgb {
            red: rgb.r,
            green: rgb.g,
            blue: rgb.b,
        }),
    }
}

fn style(style: &RioStyle) -> Style {
    let flags = style.flags;
    Style {
        foreground: color(style.fg),
        background: color(style.bg),
        underline: flags.underline_kind().map(|kind| match kind {
            UnderlineKind::Single => Underline::Single,
            UnderlineKind::Double => Underline::Double,
            UnderlineKind::Curly => Underline::Curly,
            UnderlineKind::Dotted => Underline::Dotted,
            UnderlineKind::Dashed => Underline::Dashed,
        }),
        underline_color: style.underline_color.map_or(Color::Default, color),
        attributes: Attributes {
            bold: flags.contains(StyleFlags::BOLD),
            dim: flags.contains(StyleFlags::DIM),
            italic: flags.contains(StyleFlags::ITALIC),
            blink: flags.intersects(StyleFlags::ALL_BLINK),
            inverse: flags.contains(StyleFlags::INVERSE),
            invisible: flags.contains(StyleFlags::HIDDEN),
            strikethrough: flags.contains(StyleFlags::STRIKEOUT),
            overline: flags.contains(OVERLINE),
        },
    }
}
