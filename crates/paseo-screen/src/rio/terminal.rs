//! rio-vt's terminal with the behavior of xterm.js.

use rio_vt::ansi::mode::{Mode, NamedMode, NamedPrivateMode, PrivateMode};
use rio_vt::ansi::{
    ClearMode, CursorShape as RioShape, KeyboardModes, KeyboardModesApplyBehavior, LineClearMode,
    TabulationClearMode,
};
use rio_vt::config::colors::{AnsiColor, ColorRgb};
use rio_vt::crosswords::attr::Attr;
use rio_vt::crosswords::grid::row::{Row, SemanticPrompt};
use rio_vt::crosswords::grid::{Dimensions, Grid};
use rio_vt::crosswords::pos::{CharsetIndex, Column, Cursor, Line, Pos, StandardCharset};
use rio_vt::crosswords::square::{CellFlags, Hyperlink, Square, Wide};
use rio_vt::crosswords::style::Style;
use rio_vt::crosswords::{Crosswords, CrosswordsSize, Mode as Flags};
use rio_vt::event::{EventListener, ProgramStatus, ProgressReport, WindowId};
use rio_vt::performer::handler::{Handler, ScpCharPath, ScpUpdateMode};

use super::clusters::Cluster;
use super::tab_stops::TabStops;
use super::{OVERLINE, content, is_linked, place_of_cursor, resizing};
use crate::cell::Content;
use crate::engine::{CursorShape, CursorStyle, Question, Signal};
use crate::size::Size;

/// rio-vt's own events are not used, because its answers differ from those of Paseo.
#[derive(Clone)]
struct Nobody;

impl EventListener for Nobody {}

/// The rows that scroll, from the first to before the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Margins {
    top: usize,
    end: usize,
}

impl Margins {
    fn contain(self, row: usize) -> bool {
        (self.top..self.end).contains(&row)
    }
}

/// What xterm.js keeps for each of the two screens, and rio-vt in other ways.
#[derive(Debug, Clone)]
struct Side {
    margins: Margins,
    tabs: TabStops,
    /// Whether the oldest line continues one that is gone.
    first_continues: bool,
    /// xterm.js keeps the lines in a ring. This is the place of the oldest one in it, which matters
    /// only for a mistake that [`resizing`] has to repeat.
    ring_start: usize,
    /// The line of the saved cursor. xterm.js counts it from the oldest line, so it moves when the
    /// history grows.
    saved_line: usize,
    saved_charsets: Vec<StandardCharset>,
    saved_charset: CharsetIndex,
    saved_origin: bool,
    saved_wraparound: bool,
    /// The style that was saved belonged to a link.
    saved_linked: bool,
}

impl Side {
    fn new(columns: usize, rows: usize) -> Self {
        Self {
            margins: Margins { top: 0, end: rows },
            tabs: TabStops::new(columns),
            first_continues: false,
            ring_start: 0,
            saved_line: 0,
            saved_charsets: vec![],
            saved_charset: CharsetIndex::G0,
            saved_origin: false,
            saved_wraparound: true,
            saved_linked: false,
        }
    }
}

pub struct Terminal {
    vt: Crosswords<Nobody>,
    signals: Vec<Signal>,
    history: usize,
    /// The main screen and the alternate one.
    sides: [Side; 2],
    /// The cursor that the main screen saved, which rio-vt overwrites on every switch.
    main_saved: Cursor<Square>,
    /// The link that is open. In xterm.js text can come without it, until the next code that has to
    /// do with underlines.
    link: Option<Hyperlink>,
    cursor_style: Option<CursorStyle>,
    reports_pixels: bool,
    wraps_backwards: bool,
    /// The character sets that programs chose, which both screens share. The rest are plain.
    charsets: Vec<StandardCharset>,
    charset: CharsetIndex,
    /// The text before the cursor, if nothing else came after it. Only then can a mark join it.
    last: Option<Cluster>,
    /// The next text starts a new piece of output, or comes after the size changed.
    fresh: bool,
    /// The next line feed comes from a sequence that only moves the cursor.
    index_next: bool,
    repeats: Option<Repeat>,
    lost_lines: u64,
    resets: u64,
}

/// Text that is written again.
enum Repeat {
    /// It is still in the cell before the cursor.
    Last,
    Text(Vec<char>),
}

impl Terminal {
    pub fn new(size: Size, history: usize) -> Self {
        let (columns, rows) = (usize::from(size.columns()), usize::from(size.rows()));
        let size = CrosswordsSize::new(columns, rows);
        let window = WindowId::from(0);
        let vt = Crosswords::new(size, RioShape::Block, Nobody, window, 0, history);
        Self {
            vt,
            signals: vec![],
            history,
            sides: [Side::new(columns, rows), Side::new(columns, rows)],
            main_saved: Cursor::default(),
            link: None,
            cursor_style: None,
            reports_pixels: false,
            wraps_backwards: false,
            charsets: vec![],
            charset: CharsetIndex::G0,
            last: None,
            fresh: true,
            index_next: false,
            repeats: None,
            lost_lines: 0,
            resets: 0,
        }
    }

    pub fn grid(&self) -> &Grid<Square> {
        &self.vt.grid
    }

    pub fn mode(&self) -> Flags {
        self.vt.mode()
    }

    pub fn is_alternate(&self) -> bool {
        self.mode().contains(Flags::ALT_SCREEN)
    }

    /// Whether the oldest line of the screen in use continues one that is gone.
    pub fn first_continues(&self) -> bool {
        self.side().first_continues
    }

    pub fn first_of_main_continues(&self) -> bool {
        self.sides[0].first_continues
    }

    pub fn lost_lines(&self) -> u64 {
        self.lost_lines
    }

    pub fn resets(&self) -> u64 {
        self.resets
    }

    pub fn cursor_style(&self) -> Option<CursorStyle> {
        self.cursor_style
    }

    pub fn reports_pixels(&self) -> bool {
        self.reports_pixels
    }

    pub fn wraps_backwards(&self) -> bool {
        self.wraps_backwards
    }

    pub fn signal(&mut self, signal: Signal) {
        self.last = None;
        self.signals.push(signal);
    }

    pub fn take_signals(&mut self) -> Vec<Signal> {
        std::mem::take(&mut self.signals)
    }

    pub fn ask_for_cursor(&mut self, private: bool) {
        let (column, row) = self.cursor();
        self.signal(Signal::Question(Question::Cursor {
            row: row + 1,
            column: column + 1,
            private,
        }));
    }

    pub fn set_overline(&mut self, on: bool) {
        self.last = None;
        self.vt
            .grid
            .update_template_style(|style| style.flags.set(OVERLINE, on));
    }

    /// Reads the main screen, also while the alternate one is in use.
    pub fn on_main<R>(&mut self, read: impl FnOnce(&Grid<Square>) -> R) -> R {
        if !self.is_alternate() {
            return read(&self.vt.grid);
        }
        // Switching erases the alternate screen, so it is put back afterwards.
        let alternate = self.vt.grid.clone();
        let selection = self.vt.selection.take();
        self.vt.swap_alt();
        let result = read(&self.vt.grid);
        self.vt.swap_alt();
        self.vt.grid = alternate;
        self.vt.selection = selection;
        result
    }

    /// Call this before each piece of output.
    pub fn start_output(&mut self) {
        self.fresh = true;
    }

    pub fn resize(&mut self, size: Size) {
        self.fresh = true;
        let (columns, rows) = (usize::from(size.columns()), usize::from(size.rows()));
        for side in &mut self.sides {
            side.margins = Margins { top: 0, end: rows };
        }
        if (self.columns(), self.rows()) == (columns, rows) {
            return;
        }
        for side in &mut self.sides {
            side.tabs.resize(columns);
        }
        if self.rows() != rows {
            // The ring gets another size, and xterm.js makes a new one.
            self.sides.iter_mut().for_each(|side| side.ring_start = 0);
        }
        let alternate = self.is_alternate().then(|| {
            let grid = self.vt.grid.clone();
            self.vt.swap_alt();
            self.vt.grid.saved_cursor = self.main_saved.clone();
            grid
        });

        // rio-vt gets an empty screen to resize, because it would move the lines in its own way.
        let main = &self.sides[0];
        let main = resizing::Buffer::take(&mut self.vt.grid, main.first_continues, main.saved_line);
        let size = CrosswordsSize::new(columns, rows);
        self.vt.resize(size);
        let main = main.resize(
            columns,
            rows,
            resizing::Kind::Main {
                history: self.history,
                ring_start: self.sides[0].ring_start,
            },
        );
        let mut lost = main.lost_lines();
        self.sides[0].saved_line = main.saved_line();
        self.sides[0].first_continues = main.put_back(&mut self.vt.grid);

        if let Some(mut grid) = alternate {
            self.main_saved = self.vt.grid.saved_cursor.clone();
            self.vt.swap_alt();
            let side = &self.sides[1];
            let buffer = resizing::Buffer::take(&mut grid, side.first_continues, side.saved_line);
            grid.resize(false, rows, columns);
            let buffer = buffer.resize(columns, rows, resizing::Kind::Alternate);
            lost = buffer.lost_lines();
            self.sides[1].saved_line = buffer.saved_line();
            self.sides[1].first_continues = buffer.put_back(&mut grid);
            self.vt.grid = grid;
        }
        self.lost_lines += lost as u64;
    }

    pub fn soft_reset(&mut self) {
        self.last = None;
        self.vt
            .set_private_mode(NamedPrivateMode::ShowCursor.into());
        self.vt.set_private_mode(NamedPrivateMode::LineWrap.into());
        for mode in [
            NamedPrivateMode::CursorKeys,
            NamedPrivateMode::BracketedPaste,
            NamedPrivateMode::ReportFocusInOut,
            NamedPrivateMode::Origin,
        ] {
            self.vt.unset_private_mode(mode.into());
        }
        self.vt.unset_mode(NamedMode::Insert.into());
        self.vt.unset_keypad_application_mode();
        self.wraps_backwards = false;
        self.cursor_style = None;
        self.vt.terminal_attribute(Attr::Reset);
        self.set_hyperlink(None);
        self.reset_charsets();
        let (end, saved_line) = (self.rows(), self.vt.grid.history_size());
        let side = self.side_mut();
        side.margins = Margins { top: 0, end };
        side.saved_line = saved_line;
        side.saved_linked = false;
        self.vt.grid.saved_cursor = Cursor::default();
        self.show_margins();
    }

    /// Moves the cursor down, and scrolls at the end of the margins.
    pub fn index(&mut self) {
        self.index_next = true;
        self.linefeed();
    }

    pub fn index_next(&mut self) {
        self.index_next = true;
    }

    /// Text that arrives during `write` is replaced by the character before it.
    pub fn repeat_text(&mut self, write: impl FnOnce(&mut Self)) {
        self.repeats = Some(Repeat::Last);
        write(self);
        self.repeats = None;
        self.last = None;
    }
}

// Helpers.
impl Terminal {
    fn columns(&self) -> usize {
        self.vt.grid.columns()
    }

    fn rows(&self) -> usize {
        self.vt.grid.screen_lines()
    }

    /// The column and the row. The column is one past the last while the next text has to wrap.
    fn cursor(&self) -> (usize, usize) {
        place_of_cursor(&self.vt.grid)
    }

    fn row_of_cursor(&self) -> usize {
        self.cursor().1
    }

    fn set_row(&mut self, row: usize) {
        self.vt.grid.cursor.pos.row = Line(row as i32);
    }

    /// Puts the cursor in this column, or behind the last one.
    fn go_to(&mut self, column: usize) {
        let columns = self.columns();
        self.set_column(column.min(columns - 1));
        self.vt.grid.cursor.should_wrap = column >= columns;
    }

    fn set_column(&mut self, column: usize) {
        self.vt.grid.cursor.pos.col = Column(column);
        self.drop_pending_wrap();
    }

    /// Puts a cursor that waits behind the last column onto it.
    fn drop_pending_wrap(&mut self) {
        self.vt.grid.cursor.should_wrap = false;
    }

    fn side(&self) -> &Side {
        &self.sides[usize::from(self.is_alternate())]
    }

    fn side_mut(&mut self) -> &mut Side {
        let index = usize::from(self.is_alternate());
        &mut self.sides[index]
    }

    fn margins(&self) -> Margins {
        self.side().margins
    }

    fn reset_charsets(&mut self) {
        self.charsets.clear();
        self.charset = CharsetIndex::G0;
        self.show_charsets();
    }

    /// Tells rio-vt the character sets, which it keeps with the cursor of each screen.
    fn show_charsets(&mut self) {
        for (number, index) in CHARSETS.into_iter().enumerate() {
            let charset = self.charsets.get(number).copied().unwrap_or_default();
            self.vt.grid.cursor.charsets[index] = charset;
        }
        self.vt.set_active_charset(self.charset);
    }

    fn move_by_tabs(&mut self, count: u16, next: fn(&TabStops, usize) -> usize) {
        self.last = None;
        if self.vt.grid.cursor.should_wrap {
            return;
        }
        let mut column = self.cursor().0;
        for _ in 0..count {
            let stop = next(&self.side().tabs, column);
            if stop == column {
                break;
            }
            column = stop;
        }
        self.set_column(column);
    }

    fn whole_screen_scrolls(&self) -> bool {
        self.margins()
            == Margins {
                top: 0,
                end: self.rows(),
            }
    }

    /// Tells rio-vt the margins of the screen in use. The cursor stays.
    fn show_margins(&mut self) {
        let Margins { top, end } = self.margins();
        let cursor = &self.vt.grid.cursor;
        let (place, wraps) = (cursor.pos, cursor.should_wrap);
        self.vt.set_scrolling_region(top + 1, Some(end));
        self.vt.grid.cursor.pos = place;
        self.vt.grid.cursor.should_wrap = wraps;
    }

    /// An erased cell, which keeps only the background of the style that is on.
    fn blank(&mut self) -> Square {
        let grid = &mut self.vt.grid;
        let style = grid.template_style();
        if !matches!(style.bg, AnsiColor::Named(name) if (name as u16) < 16) {
            return grid.blank_with_bg(style.bg);
        }
        // `blank_with_bg` would turn it into a color of the palette of 256.
        self.styled(Style {
            bg: style.bg,
            ..Style::default()
        })
    }

    /// Scrolls the margins up by one row, for a cursor on the last one.
    fn scroll(&mut self) {
        let pen = self.vt.grid.template_style();
        let erased = Style {
            bg: pen.bg,
            ..Style::default()
        };
        if pen == erased {
            return self.vt.linefeed();
        }
        // rio-vt would give the new row the whole style.
        self.vt.grid.set_template_style(erased);
        self.vt.grid.sync_template_style();
        self.vt.linefeed();
        self.vt.grid.set_template_style(pen);
    }

    /// An empty cell in this style.
    fn styled(&mut self, style: Style) -> Square {
        let grid = &mut self.vt.grid;
        let pen = grid.template_style();
        grid.set_template_style(style);
        grid.sync_template_style();
        let cell = Square::default().with_style_id(grid.template_style_id());
        grid.set_template_style(pen);
        cell
    }

    fn pen_is_linked(&self) -> bool {
        is_linked(&self.vt.grid, self.vt.grid.cursor.template)
    }

    /// Whether the text that comes next belongs to the open link.
    fn link_pen(&mut self, linked: bool) {
        let link = self.link.clone().filter(|_| linked);
        self.vt.set_hyperlink(link);
    }

    fn fill_row(&mut self, row: usize, cell: Square) {
        let columns = self.columns();
        self.vt.grid[Line(row as i32)] = Row::from_vec(vec![cell; columns], columns);
    }

    /// Whether the text of the row runs on into the next one. The history has negative rows.
    fn runs_on(&self, row: i32) -> bool {
        if row < -(self.vt.grid.history_size() as i32) {
            return self.first_continues();
        }
        self.vt.grid[Line(row)][Column(self.columns() - 1)].wrapline()
    }

    fn set_runs_on(&mut self, row: i32, on: bool) {
        let oldest = -(self.vt.grid.history_size() as i32);
        if row == oldest - 1 {
            self.side_mut().first_continues = on;
        }
        if row < oldest || row >= self.rows() as i32 || self.runs_on(row) == on {
            return;
        }
        let last = Column(self.columns() - 1);
        self.vt.grid[Line(row)][last].set_wrapline(on);
    }

    /// For each row of the screen, whether it continues the one above, as xterm.js keeps it.
    fn continued(&self) -> Vec<bool> {
        (0..self.rows() as i32)
            .map(|row| self.runs_on(row - 1))
            .collect()
    }

    fn set_continued(&mut self, continued: &[bool]) {
        for (row, on) in continued.iter().enumerate() {
            self.set_runs_on(row as i32 - 1, *on);
        }
    }

    /// Call this before a new row comes in at the end of the margins. The oldest line falls out if
    /// the history is full, and then the next one has none above it to carry its mark.
    fn note_line_that_falls_out(&mut self) {
        let history = if self.is_alternate() { 0 } else { self.history };
        let above = self.vt.grid.history_size();
        if self.margins().top == 0 && above == history {
            self.lost_lines += 1;
            let ring = history + self.rows();
            let at_the_end = self.margins().end == self.rows();
            let side = self.side_mut();
            side.ring_start += 1;
            if at_the_end {
                side.ring_start %= ring;
            }
            self.side_mut().first_continues = self.runs_on(-(above as i32));
        }
    }

    /// Moves rows up, and none of them into the history.
    fn move_rows_up(&mut self, rows: Margins, count: usize) {
        let Margins { top, end } = rows;
        let count = count.min(end - top);
        let blank = self.blank();
        let mut continued = self.continued();
        continued[top..end].rotate_left(count);
        continued[end - count..end].fill(false);
        for row in top..end - count {
            let (to, from) = (Line(row as i32), Line((row + count) as i32));
            self.vt.grid.raw.swap(to, from);
        }
        for row in end - count..end {
            self.fill_row(row, blank);
        }
        self.set_continued(&continued);
    }

    fn move_rows_down(&mut self, rows: Margins, count: usize, blank: Square) {
        let Margins { top, end } = rows;
        let count = count.min(end - top);
        let mut continued = self.continued();
        continued[top..end].rotate_right(count);
        continued[top..top + count].fill(false);
        for row in (top + count..end).rev() {
            let (to, from) = (Line(row as i32), Line((row - count) as i32));
            self.vt.grid.raw.swap(to, from);
        }
        for row in top..top + count {
            self.fill_row(row, blank);
        }
        self.set_continued(&continued);
    }

    /// Changes the cells of the cursor's row. `change` gets them, the cursor's column and a blank
    /// cell.
    fn edit_row(&mut self, change: impl FnOnce(&mut [Square], usize, Square)) {
        let blank = self.blank();
        let (column, row) = self.cursor();
        self.change_row(row as i32, |cells| change(cells, column, blank));
    }

    /// Changes the cells of a row, which runs on as before.
    fn change_row(&mut self, row: i32, change: impl FnOnce(&mut [Square])) {
        let runs_on = self.runs_on(row);
        self.set_runs_on(row, false);
        let line = &mut self.vt.grid[Line(row)];
        change(&mut line.inner);
        // Tells rio-vt that every cell may have changed.
        line.last_mut();
        line.has_styles = true;
        line.has_extras = true;
        self.set_runs_on(row, runs_on);
    }
}

// Text. This follows xterm.js's `InputHandler.print`.
impl Terminal {
    /// Text that starts in the middle of a wide character leaves nothing of it.
    fn start_text(&mut self) {
        let (column, row) = self.cursor();
        let starts = std::mem::take(&mut self.fresh) || self.last.is_none();
        if starts && column > 0 {
            let before = self.vt.grid[Line(row as i32)][Column(column - 1)];
            if before.is_wide() {
                let blank = self.pen_cell('\0');
                self.edit_row(|cells, column, _| cells[column - 1] = blank);
            }
        }
    }

    /// So does text that ends there.
    fn end_text(&mut self) {
        let (column, row) = self.cursor();
        if column < self.columns()
            && self.vt.grid[Line(row as i32)][Column(column)].wide() == Wide::Spacer
        {
            let blank = self.pen_cell('\0');
            self.edit_row(|cells, column, _| cells[column] = blank);
        }
    }

    fn write_character(&mut self, character: char) {
        if character == BYTE_ORDER_MARK {
            return;
        }
        self.start_text();
        if character == SOFT_HYPHEN {
            return;
        }
        let character = match character {
            '\0'..='~' => self.vt.grid.cursor.charsets[self.charset].map(character),
            _ => character,
        };
        let (now, joined) = match self.last {
            None => (Cluster::start(character), None),
            Some(last) => {
                let (now, joins) = last.followed_by(character);
                (now, joins.then_some(last.width()))
            }
        };
        self.write_cluster(character, now.width(), joined);
        self.last = Some(now);
        self.end_text();
    }

    /// Writes a character that makes its cluster this wide. `joined` is the width of the text before
    /// it, if it belongs to the same cluster.
    fn write_cluster(&mut self, character: char, width: usize, joined: Option<usize>) {
        let columns = self.columns();
        let old_width = joined.unwrap_or(0);
        if self.cursor().0 + width > columns + old_width {
            if self.mode().contains(Flags::LINE_WRAP) {
                self.wrap(old_width);
            } else {
                self.set_column(columns - 1);
                if width == 2 {
                    // Without room xterm.js drops it.
                    return;
                }
            }
        }
        let (column, row) = self.cursor();
        let rest = {
            let mut rest = self.pen_cell(' ');
            rest.set_wide(Wide::Spacer);
            rest
        };
        if joined.is_some() && column > 0 {
            let before = self.vt.grid[Line(row as i32)][Column(column - 1)];
            let back = if before.wide() == Wide::Spacer { 2 } else { 1 };
            self.add_mark(column.saturating_sub(back), character, width);
            let end = column + width.saturating_sub(old_width);
            if end > column {
                self.edit_row(|cells, column, _| cells[column..end].fill(rest));
            }
            self.go_to(end);
            return;
        }
        let mut cell = self.pen_cell(character);
        if width == 2 {
            cell.set_wide(Wide::Wide);
        }
        let inserts = self.mode().contains(Flags::INSERT);
        let blank = self.pen_cell('\0');
        self.edit_row(|cells, column, _| {
            if inserts {
                insert(cells, column, width, blank);
            }
            cells[column] = cell;
            cells[column + 1..column + width].fill(rest);
        });
        self.go_to(column + width);
    }

    /// Goes on in the next row, and takes the last `moved` columns along.
    fn wrap(&mut self, moved: usize) {
        let columns = self.columns();
        let (column, row) = self.cursor();
        let from = column.saturating_sub(moved);
        let scrolls = row + 1 == self.margins().end;
        let mut taken = [Square::default(); 2];
        taken[..column - from].copy_from_slice(&self.vt.grid[Line(row as i32)].inner[from..column]);

        self.index();
        let now = self.row_of_cursor();
        self.set_runs_on(now as i32 - 1, true);
        // Below the margins the last row wraps onto itself.
        let old = if now == row && !scrolls {
            now as i32
        } else {
            now as i32 - 1
        };
        self.set_column(0);
        if moved > 0 {
            self.edit_row(|cells, _, _| {
                for (cell, mut taken) in cells.iter_mut().zip(taken).take(moved) {
                    taken.set_wrapline(false);
                    *cell = taken;
                }
            });
        }
        if from < columns && old >= -(self.vt.grid.history_size() as i32) {
            let blank = self.pen_cell('\0');
            self.change_row(old, |cells| cells[from..].fill(blank));
        }
        self.set_column(moved);
    }

    /// Adds a character to the text of a cell in the cursor's row, which may get wider.
    fn add_mark(&mut self, column: usize, mark: char, width: usize) {
        let row = self.row_of_cursor() as i32;
        let mut cell = self.vt.grid[Line(row)][Column(column)];
        match content(cell) {
            Content::Blank | Content::Rest => {
                let style = self.vt.grid.style_of(&cell);
                cell = self.styled(style);
                cell.set_c(mark);
            }
            Content::Narrow | Content::Wide => {
                let table = &self.vt.grid.extras_table;
                let extras = cell.extras_id_checked().and_then(|id| table.get(id));
                let mut extras = extras.cloned().unwrap_or_default();
                if extras.zerowidth.len() < MOST_MARKS {
                    extras.zerowidth.push(mark);
                    // It is 0 when rio-vt has no space left.
                    let id = self.vt.grid.alloc_extras(extras);
                    if id != 0 {
                        cell.set_extras_id(Some(id));
                        cell.insert_cell_flag(CellFlags::GRAPHEME);
                    }
                }
            }
        }
        cell.set_wide(if width == 2 { Wide::Wide } else { Wide::Narrow });
        cell.set_wrapline(false);
        self.change_row(row, |cells| cells[column] = cell);
    }

    /// A cell with this character, in the style and the link that are on.
    fn pen_cell(&mut self, character: char) -> Square {
        let grid = &mut self.vt.grid;
        grid.sync_template_style();
        let template = grid.cursor.template;
        let mut cell = Square::default().with_style_id(template.style_id());
        cell.set_extras_id(template.extras_id());
        cell.set_cell_flags(template.cell_flags());
        cell.set_c(character);
        cell
    }

    /// Writes plain text that fits in the row.
    fn write_plain(&mut self, text: &str) {
        let (column, row) = self.cursor();
        let row = row as i32;
        let end = column + text.len();
        let runs_on = self.runs_on(row);
        let cells = &mut self.vt.grid[Line(row)].inner[column..end];
        if cells.iter().any(|cell| cell.needs_wide_cleanup()) {
            // rio-vt would clean up around them in its own way.
            cells.fill(Square::default());
        }
        self.vt.input_ascii_str(text);
        if end == self.columns() {
            self.set_runs_on(row, runs_on);
        }
    }

    /// The text of the cluster before the cursor.
    fn last_text(&self) -> Vec<char> {
        let (column, row) = self.cursor();
        let width = self.last.map_or(1, Cluster::width);
        let Some(column) = column.checked_sub(width) else {
            return vec![];
        };
        let place = Pos::new(Line(row as i32), Column(column));
        match content(self.vt.grid[place]) {
            Content::Blank | Content::Rest => vec![],
            Content::Narrow | Content::Wide => self.vt.grid.cell_text(place).collect(),
        }
    }
}

/// Makes room as xterm.js's `BufferLine.insertCells` does.
fn insert(cells: &mut [Square], column: usize, count: usize, blank: Square) {
    if column > 0 && cells[column - 1].is_wide() {
        cells[column - 1] = blank;
    }
    let count = count.min(cells.len() - column);
    cells[column..].rotate_right(count);
    cells[column..column + count].fill(blank);
    if let Some(last) = cells.last_mut().filter(|last| last.is_wide()) {
        *last = blank;
    }
}

/// Blanks cells as xterm.js's `BufferLine.replaceCells` does, with no half of a wide character left.
fn erase(cells: &mut [Square], from: usize, to: usize, blank: Square) {
    let to = to.min(cells.len());
    if from > 0 && from <= cells.len() && cells[from - 1].is_wide() {
        cells[from - 1] = blank;
    }
    if to > 0 && to < cells.len() && cells[to - 1].is_wide() {
        cells[to] = blank;
    }
    if from < to {
        cells[from..to].fill(blank);
    }
}

/// Operations that rio-vt does as xterm.js.
macro_rules! leave_to_rio {
    ($($name:ident($($argument:ident: $type:ty),*);)*) => {
        $(fn $name(&mut self, $($argument: $type),*) {
            self.last = None;
            self.vt.$name($($argument),*);
        })*
    };
}

impl Handler for Terminal {
    leave_to_rio! {
        bell();
        carriage_return();
        command_end(exit_code: Option<i32>);
        command_start();
        decaln();
        goto(line: Line, column: Column);
        goto_col(column: Column);
        goto_line(line: Line);
        move_backward(columns: Column);
        move_forward(columns: Column);
        newline();
        pop_keyboard_modes(count: u16);
        prompt_start();
        push_keyboard_mode(mode: KeyboardModes);
        reset_color(index: usize);
        set_color(index: usize, color: ColorRgb);
        set_current_directory(path: Option<std::path::PathBuf>);
        set_cursor_shape(shape: RioShape);
        set_keyboard_mode(mode: KeyboardModes, behavior: KeyboardModesApplyBehavior);
        set_keypad_application_mode();
        set_mode(mode: Mode);
        set_modify_other_keys(level: u8);
        set_program_status(status: ProgramStatus);
        set_progress_report(report: ProgressReport);
        set_scp(path: ScpCharPath, update: ScpUpdateMode);
        set_semantic_prompt(prompt: SemanticPrompt);
        substitute();
        unset_keypad_application_mode();
        unset_mode(mode: Mode);
    }

    fn input(&mut self, character: char) {
        let Some(repeat) = self.repeats.take() else {
            return self.write_character(character);
        };
        // Only text that came right before the sequence is repeated.
        if self.last.is_none() {
            self.repeats = Some(repeat);
            return;
        }
        let text = match repeat {
            Repeat::Last => self.last_text(),
            Repeat::Text(text) => text,
        };
        for character in &text {
            self.write_character(*character);
        }
        self.repeats = Some(Repeat::Text(text));
    }

    fn input_ascii_str(&mut self, text: &str) {
        let is_plain = self.vt.grid.cursor.charsets[self.charset] == StandardCharset::Ascii
            && !self.mode().contains(Flags::INSERT);
        let wraps = self.mode().contains(Flags::LINE_WRAP);
        let mut rest = text;
        while !rest.is_empty() {
            let room = self.columns() - self.cursor().0;
            let joins = self.last.is_some_and(Cluster::joins_ascii);
            if !is_plain || joins || room == 0 && !wraps {
                self.write_character(char::from(rest.as_bytes()[0]));
                rest = &rest[1..];
                continue;
            }
            self.start_text();
            if room == 0 {
                self.wrap(0);
            }
            let room = self.columns() - self.cursor().0;
            let (now, later) = rest.split_at(room.min(rest.len()));
            self.write_plain(now);
            self.last = Some(Cluster::PLAIN);
            self.end_text();
            rest = later;
        }
    }

    fn input_codepoints(&mut self, text: &[u32]) {
        for &code in text {
            self.input(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
    }

    fn terminal_attribute(&mut self, attribute: Attr) {
        self.last = None;
        let attribute = match attribute {
            // This is the code 21, which xterm.js reads in the newer way.
            Attr::CancelBold => Attr::DoubleUnderline,
            // xterm.js does not know the code 6.
            Attr::BlinkFast => return,
            attribute => attribute,
        };
        let brings_link_back = matches!(
            attribute,
            Attr::Reset
                | Attr::Underline
                | Attr::DoubleUnderline
                | Attr::Undercurl
                | Attr::DottedUnderline
                | Attr::DashedUnderline
                | Attr::CancelUnderline
                | Attr::UnderlineColor(_)
        );
        self.vt.terminal_attribute(attribute);
        if brings_link_back && self.link.is_some() && !self.pen_is_linked() {
            self.vt.set_hyperlink(self.link.clone());
        }
    }

    fn set_hyperlink(&mut self, link: Option<Hyperlink>) {
        self.last = None;
        self.link.clone_from(&link);
        self.vt.set_hyperlink(link);
    }

    fn set_title(&mut self, title: Option<String>) {
        self.signal(Signal::Title(title.unwrap_or_default()));
    }

    /// Paseo does not allow programs to keep a stack of titles.
    fn push_title(&mut self) {
        self.last = None;
    }

    fn pop_title(&mut self) {
        self.last = None;
    }

    fn identify_terminal(&mut self, prefix: Option<char>) {
        self.last = None;
        if prefix.is_none() {
            self.signal(Signal::Question(Question::Attributes));
        }
    }

    fn device_status(&mut self, question: usize) {
        self.last = None;
        match question {
            5 => self.signal(Signal::Question(Question::Status)),
            6 => self.ask_for_cursor(false),
            _ => {}
        }
    }

    fn report_private_mode(&mut self, mode: PrivateMode) {
        self.last = None;
        if mode.raw() == SCHEME_NEWS {
            self.signal(Signal::Question(Question::SchemeNews));
        }
    }

    fn dynamic_color_sequence(&mut self, code: String, _: usize, _: &str) {
        self.last = None;
        let question = match code.as_str() {
            "10" => Question::Foreground,
            "11" => Question::Background,
            "12" => Question::CursorColor,
            _ => return,
        };
        self.signal(Signal::Question(question));
    }

    fn set_cursor_style(&mut self, shape: Option<RioShape>, blinking: bool) {
        self.last = None;
        self.cursor_style = shape.map(|shape| CursorStyle {
            shape: match shape {
                RioShape::Underline => CursorShape::Underline,
                RioShape::Beam => CursorShape::Bar,
                RioShape::Block | RioShape::Hidden => CursorShape::Block,
            },
            blinking,
        });
        self.vt.set_cursor_style(shape, blinking);
    }

    fn reset_state(&mut self) {
        self.resets += 1;
        // xterm.js keeps these two.
        let kept = self.mode() & (Flags::SHOW_CURSOR | Flags::LINE_FEED_NEW_LINE);
        self.vt.reset_state();
        if !kept.contains(Flags::SHOW_CURSOR) {
            self.vt
                .unset_private_mode(NamedPrivateMode::ShowCursor.into());
        }
        if kept.contains(Flags::LINE_FEED_NEW_LINE) {
            self.vt.set_mode(NamedMode::LineFeedNewLine.into());
        }
        let (columns, rows) = (self.columns(), self.rows());
        self.sides = [Side::new(columns, rows), Side::new(columns, rows)];
        self.link = None;
        self.cursor_style = None;
        self.reports_pixels = false;
        self.wraps_backwards = false;
        self.reset_charsets();
        self.signal(Signal::SchemeNews(false));
    }

    fn set_private_mode(&mut self, mode: PrivateMode) {
        self.last = None;
        match mode.raw() {
            SCHEME_NEWS => self.signal(Signal::SchemeNews(true)),
            ALTERNATE_AND_CURSOR if self.is_alternate() => self.save_cursor_position(),
            code @ (OLD_ALTERNATE | ALTERNATE | ALTERNATE_AND_CURSOR) if !self.is_alternate() => {
                if code == ALTERNATE_AND_CURSOR {
                    self.save_cursor_position();
                }
                self.main_saved = self.vt.grid.saved_cursor.clone();
                self.vt.set_private_mode(SWITCH.into());
                self.show_charsets();
                self.show_margins();
                let blank = self.blank();
                for row in 0..self.rows() {
                    self.fill_row(row, blank);
                }
            }
            OLD_ALTERNATE | ALTERNATE => {}
            SAVED_CURSOR => self.save_cursor_position(),
            REVERSE_WRAPAROUND => self.wraps_backwards = true,
            // 132 columns, which only change the character sets here.
            WIDE_COLUMNS => {}
            KEYPAD => self.vt.set_keypad_application_mode(),
            code @ (SGR_MOUSE | SGR_PIXELS) => {
                self.vt.set_private_mode(NamedPrivateMode::SgrMouse.into());
                self.reports_pixels = code == SGR_PIXELS;
            }
            ORIGIN => {
                self.vt.set_private_mode(mode);
                self.vt.goto(Line(0), Column(0));
            }
            _ => self.vt.set_private_mode(mode),
        }
    }

    fn unset_private_mode(&mut self, mode: PrivateMode) {
        self.last = None;
        match mode.raw() {
            SCHEME_NEWS => self.signal(Signal::SchemeNews(false)),
            code @ (OLD_ALTERNATE | ALTERNATE | ALTERNATE_AND_CURSOR) if self.is_alternate() => {
                let (columns, rows) = (self.columns(), self.rows());
                let cursor = &self.vt.grid.cursor;
                let (place, wraps) = (cursor.pos, cursor.should_wrap);
                let (style, linked) = (self.vt.grid.template_style(), self.pen_is_linked());
                self.vt.unset_private_mode(SWITCH.into());
                self.vt.grid.saved_cursor = self.main_saved.clone();
                let gone = &mut self.sides[1];
                gone.first_continues = false;
                gone.margins = Margins { top: 0, end: rows };
                gone.tabs = TabStops::new(columns);
                self.show_margins();
                self.show_charsets();
                if code == ALTERNATE_AND_CURSOR {
                    self.restore_cursor_position();
                } else {
                    // The cursor stays where the other screen had it.
                    self.vt.grid.cursor.pos = place;
                    self.vt.grid.cursor.should_wrap = wraps;
                    self.vt.grid.set_template_style(style);
                    self.link_pen(linked);
                }
            }
            ALTERNATE_AND_CURSOR | SAVED_CURSOR => self.restore_cursor_position(),
            OLD_ALTERNATE | ALTERNATE => {}
            REVERSE_WRAPAROUND => self.wraps_backwards = false,
            WIDE_COLUMNS => {}
            KEYPAD => self.vt.unset_keypad_application_mode(),
            // xterm.js always measures in clusters.
            CLUSTERS => {}
            SGR_MOUSE | SGR_PIXELS => {
                self.vt
                    .unset_private_mode(NamedPrivateMode::SgrMouse.into());
                self.reports_pixels = false;
            }
            ORIGIN => {
                self.vt.unset_private_mode(mode);
                self.vt.goto(Line(0), Column(0));
            }
            _ => self.vt.unset_private_mode(mode),
        }
    }

    fn set_active_charset(&mut self, index: CharsetIndex) {
        self.last = None;
        self.charset = index;
        self.vt.set_active_charset(index);
    }

    fn configure_charset(&mut self, index: CharsetIndex, charset: StandardCharset) {
        self.last = None;
        let number = index as usize;
        if self.charsets.len() <= number {
            self.charsets.resize(number + 1, StandardCharset::Ascii);
        }
        self.charsets[number] = charset;
        self.vt.configure_charset(index, charset);
    }

    fn save_cursor_position(&mut self) {
        self.last = None;
        let mode = self.mode();
        let line = self.vt.grid.history_size() + self.row_of_cursor();
        let linked = self.pen_is_linked();
        let (charsets, charset) = (self.charsets.clone(), self.charset);
        let side = self.side_mut();
        side.saved_line = line;
        side.saved_linked = linked;
        side.saved_charsets = charsets;
        side.saved_charset = charset;
        side.saved_origin = mode.contains(Flags::ORIGIN);
        side.saved_wraparound = mode.contains(Flags::LINE_WRAP);
        self.vt.save_cursor_position();
    }

    fn restore_cursor_position(&mut self) {
        self.last = None;
        self.vt.restore_cursor_position();
        let saved = self.side().clone();
        self.link_pen(saved.saved_linked);
        // Sets that were still plain, because no program had chosen any, do not come back.
        let count = saved.saved_charsets.len();
        if self.charsets.len() < count {
            self.charsets.resize(count, StandardCharset::Ascii);
        }
        self.charsets[..count].copy_from_slice(&saved.saved_charsets);
        self.charset = saved.saved_charset;
        self.show_charsets();
        self.drop_pending_wrap();
        let row = saved.saved_line.saturating_sub(self.vt.grid.history_size());
        self.set_row(row.min(self.rows() - 1));
        for (mode, on) in [
            (NamedPrivateMode::Origin, saved.saved_origin),
            (NamedPrivateMode::LineWrap, saved.saved_wraparound),
        ] {
            if on {
                self.vt.set_private_mode(mode.into());
            } else {
                self.vt.unset_private_mode(mode.into());
            }
        }
    }

    fn set_scrolling_region(&mut self, top: usize, bottom: Option<usize>) {
        self.last = None;
        let rows = self.rows();
        let end = bottom.unwrap_or(rows).min(rows);
        if top < end {
            self.side_mut().margins = Margins { top: top - 1, end };
        }
        self.vt.set_scrolling_region(top, Some(end));
    }

    fn move_up(&mut self, count: usize) {
        self.last = None;
        self.drop_pending_wrap();
        let row = self.row_of_cursor();
        let top = self.margins().top;
        // The margins hold only a cursor that is inside of them.
        let most = if row >= top { row - top } else { row };
        self.set_row(row - count.min(most));
    }

    fn move_down(&mut self, count: usize) {
        self.last = None;
        self.drop_pending_wrap();
        let row = self.row_of_cursor();
        let end = self.margins().end;
        let end = if row < end { end } else { self.rows() };
        self.set_row(row + count.min(end - 1 - row));
    }

    fn move_up_and_cr(&mut self, count: usize) {
        self.move_up(count);
        self.vt.carriage_return();
    }

    fn move_down_and_cr(&mut self, count: usize) {
        self.move_down(count);
        self.vt.carriage_return();
    }

    fn scroll_up(&mut self, count: usize) {
        self.last = None;
        self.move_rows_up(self.margins(), count);
    }

    fn scroll_down(&mut self, count: usize) {
        self.last = None;
        // Only here xterm.js does not use the background that is on.
        self.move_rows_down(self.margins(), count, Square::default());
    }

    fn delete_lines(&mut self, count: usize) {
        self.last = None;
        self.drop_pending_wrap();
        let (top, margins) = (self.row_of_cursor(), self.margins());
        if margins.contain(top) {
            self.move_rows_up(Margins { top, ..margins }, count);
            self.set_column(0);
        }
    }

    fn insert_blank_lines(&mut self, count: usize) {
        self.last = None;
        self.drop_pending_wrap();
        let (top, margins) = (self.row_of_cursor(), self.margins());
        if margins.contain(top) {
            let blank = self.blank();
            self.move_rows_down(Margins { top, ..margins }, count, blank);
            self.set_column(0);
        }
    }

    fn reverse_index(&mut self) {
        self.last = None;
        self.drop_pending_wrap();
        let (row, margins) = (self.row_of_cursor(), self.margins());
        if row == margins.top {
            let blank = self.blank();
            self.move_rows_down(margins, 1, blank);
        } else if row > 0 {
            self.set_row(row - 1);
        }
    }

    fn insert_blank(&mut self, count: usize) {
        self.last = None;
        self.drop_pending_wrap();
        self.edit_row(|cells, column, blank| {
            if column > 0 && cells[column - 1].is_wide() {
                cells[column - 1] = blank;
            }
            let columns = cells.len();
            let count = count.min(columns - column);
            cells.copy_within(column..columns - count, column + count);
            cells[column..column + count].fill(blank);
            if cells[columns - 1].is_wide() {
                cells[columns - 1] = blank;
            }
        });
    }

    fn delete_chars(&mut self, count: usize) {
        self.last = None;
        self.drop_pending_wrap();
        self.edit_row(|cells, column, blank| {
            let columns = cells.len();
            let count = count.min(columns - column);
            cells.copy_within(column + count.., column);
            cells[columns - count..].fill(blank);
            if column > 0 && cells[column - 1].is_wide() {
                cells[column - 1] = blank;
            }
            if cells[column].is_spacer() {
                cells[column] = blank;
            }
        });
    }

    fn erase_chars(&mut self, count: Column) {
        self.last = None;
        self.drop_pending_wrap();
        self.edit_row(|cells, column, blank| {
            erase(cells, column, column.saturating_add(count.0), blank);
        });
    }

    fn backspace(&mut self) {
        self.last = None;
        if !self.wraps_backwards {
            return self.vt.backspace();
        }
        if self.vt.grid.cursor.should_wrap {
            // The first step back from a full row reaches its last cell.
            return self.drop_pending_wrap();
        }
        let (column, row) = self.cursor();
        let Margins { top, end } = self.margins();
        let above = row as i32 - 1;
        if column > 0 || row <= top || row >= end || !self.runs_on(above) {
            return self.vt.backspace();
        }
        self.set_runs_on(above, false);
        self.set_row(row - 1);
        let last = self.columns() - 1;
        // The gap that a wide character left there is not a place to go to.
        let gap = content(self.vt.grid[Line(above)][Column(last)]) == Content::Blank;
        self.set_column(last - usize::from(gap));
    }

    fn set_horizontal_tabstop(&mut self) {
        self.last = None;
        let column = self.cursor().0;
        self.side_mut().tabs.set(column, true);
    }

    fn clear_tabs(&mut self, mode: TabulationClearMode) {
        self.last = None;
        let column = self.cursor().0;
        match mode {
            TabulationClearMode::Current => self.side_mut().tabs.set(column, false),
            TabulationClearMode::All => self.side_mut().tabs.clear(),
        }
    }

    fn put_tab(&mut self, count: u16) {
        self.move_forward_tabs(count);
    }

    fn move_forward_tabs(&mut self, count: u16) {
        self.move_by_tabs(count, TabStops::after);
    }

    fn move_backward_tabs(&mut self, count: u16) {
        self.move_by_tabs(count, TabStops::before);
    }

    fn linefeed(&mut self) {
        self.last = None;
        let only_moves = std::mem::take(&mut self.index_next);
        let row = self.row_of_cursor();
        let margins = self.margins();
        let scrolls = row + 1 == margins.end;
        let continued = (scrolls && !self.whole_screen_scrolls()).then(|| self.continued());
        if scrolls {
            self.note_line_that_falls_out();
            self.scroll();
        } else {
            self.vt.linefeed();
        }
        if !only_moves && self.mode().contains(Flags::LINE_FEED_NEW_LINE) {
            self.vt.carriage_return();
        }
        self.drop_pending_wrap();

        let now = self.row_of_cursor();
        if let Some(mut continued) = continued {
            continued.remove(margins.top);
            continued.insert(row, false);
            self.set_continued(&continued);
        } else if scrolls || now != row && !only_moves {
            self.set_runs_on(now as i32 - 1, false);
        }
    }

    fn clear_line(&mut self, mode: LineClearMode) {
        self.last = None;
        let (column, row) = self.cursor();
        self.edit_row(|cells, column, blank| match mode {
            LineClearMode::Right => erase(cells, column, usize::MAX, blank),
            LineClearMode::Left => erase(cells, 0, column + 1, blank),
            LineClearMode::All => erase(cells, 0, usize::MAX, blank),
        });
        let whole = match mode {
            LineClearMode::Right => column == 0,
            LineClearMode::Left => false,
            LineClearMode::All => true,
        };
        if whole {
            self.set_runs_on(row as i32 - 1, false);
        }
    }

    fn clear_screen(&mut self, mode: ClearMode) {
        self.last = None;
        let (column, row) = self.cursor();
        let mut continued = self.continued();
        let gone = match mode {
            // rio-vt moves the screen into the history. xterm.js clears it in place.
            ClearMode::All => 0..self.rows(),
            ClearMode::Below => {
                self.edit_row(|cells, column, blank| erase(cells, column, usize::MAX, blank));
                if column == 0 {
                    continued[row] = false;
                }
                row + 1..self.rows()
            }
            ClearMode::Above => {
                self.edit_row(|cells, column, blank| erase(cells, 0, column + 1, blank));
                continued[row] = false;
                0..row
            }
            ClearMode::Saved => {
                let history = self.vt.grid.history_size();
                self.lost_lines += history as u64;
                self.side_mut().ring_start += history;
                self.vt.clear_screen(mode);
                self.side_mut().first_continues = continued[0];
                return;
            }
        };
        let blank = self.blank();
        for row in gone {
            self.fill_row(row, blank);
            continued[row] = false;
        }
        self.set_continued(&continued);
        if matches!(mode, ClearMode::Above) && column + 1 >= self.columns() {
            // xterm.js counts this row from the top of the history, which must be a mistake.
            let row = row as i32 - self.vt.grid.history_size() as i32;
            self.set_runs_on(row, false);
        }
    }
}

const CHARSETS: [CharsetIndex; 4] = [
    CharsetIndex::G0,
    CharsetIndex::G1,
    CharsetIndex::G2,
    CharsetIndex::G3,
];

const BYTE_ORDER_MARK: char = '\u{feff}';
const SOFT_HYPHEN: char = '\u{ad}';
/// More than any script needs. Each one copies those before it.
const MOST_MARKS: usize = 64;

const SWITCH: NamedPrivateMode = NamedPrivateMode::SwapScreenAndSetRestoreCursor;

// The numbers of private modes.
const WIDE_COLUMNS: u16 = 3;
const ORIGIN: u16 = 6;
const REVERSE_WRAPAROUND: u16 = 45;
const OLD_ALTERNATE: u16 = 47;
const KEYPAD: u16 = 66;
const SGR_MOUSE: u16 = 1006;
const SGR_PIXELS: u16 = 1016;
const ALTERNATE: u16 = 1047;
const SAVED_CURSOR: u16 = 1048;
/// The alternate screen, with the cursor saved before it and restored after it.
const ALTERNATE_AND_CURSOR: u16 = 1049;
const CLUSTERS: u16 = 2027;
const SCHEME_NEWS: u16 = 2031;
