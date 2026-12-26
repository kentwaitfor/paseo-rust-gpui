//! One terminal as a person uses it: what is in view and selected, and what goes to the program.
//!
//! What a method returns as text is to be sent to the program.

use std::time::Duration;

use crate::blinking::Blinking;
use crate::drawing;
use crate::engine::{Engine, Modes};
use crate::keyboard::{self, Held, Key, Modifiers, Press, Reaction, System};
use crate::links::Link;
use crate::modes::{InputModes, ModeTracker};
use crate::mouse::{Action, Button, Event, Place, Reporter, Tracking, Wheel, wheel_as_arrow};
use crate::moving;
use crate::paste;
use crate::paths;
use crate::screen::{Cell, Cursor, Screen};
use crate::scrolling::{self, Extent, Reveal, Scroll, Slider};
use crate::search::{Found, Mark, Search, Way, Zone};
use crate::selection::{Begin, Point, Selection};
use crate::size::Size;
use crate::touching::{self, Handle, Touching};

pub struct Terminal<E> {
    engine: E,
    system: System,
    /// Width and height in points.
    cell: (f64, f64),
    tracker: ModeTracker,
    scroll: Scroll,
    /// The first row that was in view before a program took the full screen.
    /// `None` if it was the last one possible.
    normal_row: Option<usize>,
    scrollbar: Reveal,
    selection: Selection,
    /// What a finger selected. It takes the place of the other selection.
    touching: Touching,
    pressed: Option<Pressed>,
    wheel: Wheel,
    reporter: Reporter,
    link: LinkUnderMouse,
    search: Search,
    bar: Bar,
    /// When the selection scrolls again, while the button is down.
    scrolls_at: Duration,
    blinking: Blinking,
    focused: bool,
    /// There is no cursor before the terminal had the focus once.
    has_cursor: bool,
    /// Nothing in the output is to be answered now.
    replays: bool,
}

/// The bar in which the person says what to look for. It lies over a corner of the terminal.
#[derive(Debug, Default)]
struct Bar {
    /// In points.
    height: f64,
    /// Where it begins, from the left.
    left: f64,
    /// The row at the top of the view when it was put where it is.
    row: usize,
    /// At the bottom, because it would cover what was found.
    is_low: bool,
}

/// What the button does that is down.
#[derive(Debug, Clone, Copy)]
enum Pressed {
    /// The program hears about it.
    Reported,
    Selecting {
        since: Duration,
    },
    /// The scrollbar, with the slider and the mouse as they were at first.
    Sliding(Slider, f64),
}

/// It is looked for when the mouse gets to another cell.
#[derive(Debug, Default)]
struct LinkUnderMouse {
    /// The last place of the mouse in the terminal, and the row and the column there.
    mouse: Option<(Mouse, (usize, usize))>,
    link: Option<Link>,
    /// The one on which a button went down.
    pressed: Option<Link>,
    paths: Paths,
}

/// The paths in the line under the mouse.
#[derive(Debug, Default)]
struct Paths {
    row: Option<usize>,
    /// What looks like a path.
    all: Vec<Link>,
    /// Those that lead somewhere. Empty until somebody told which ones do.
    links: Vec<Link>,
    /// Somebody still has to ask for `all`.
    are_new: bool,
}

impl Paths {
    /// Keeps what is known if the line still has the same ones at the same place.
    fn look(&mut self, engine: &impl Engine, row: usize) {
        if self.row != Some(row) {
            self.row = Some(row);
            let all = paths::paths(engine, row);
            if all != self.all {
                self.are_new = !all.is_empty();
                self.all = all;
                self.links.clear();
            }
        }
    }

    fn at(&self, row: usize, column: usize) -> Option<Link> {
        self.links
            .iter()
            .find(|link| link.covers(row, column))
            .cloned()
    }
}

/// What the user clicked on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    /// The address of a web page.
    Page(String),
    /// A path, such as `src/main.rs:12`.
    Path(String),
}

fn texts(links: &[Link]) -> Vec<String> {
    links.iter().map(|link| link.address.clone()).collect()
}

/// The mouse. It counts in points from the top left of the first cell, and can be outside.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mouse {
    pub x: f64,
    pub y: f64,
    pub modifiers: Modifiers,
}

/// How far a wheel turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    /// In steps of a wheel that has steps.
    pub up: f64,
    /// As a browser would tell it, in points.
    pub down: f64,
}

/// What the terminal wants from the app after a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    Send(String),
    /// The held modifiers are used up.
    SendHeld(String),
    Copy(String),
    Paste,
    Find,
    /// The key was used.
    Nothing,
}

impl<E: Engine> Terminal<E> {
    /// The size of a cell is in points.
    pub fn new(engine: E, system: System, cell: (f64, f64)) -> Self {
        Self {
            engine,
            system,
            cell,
            tracker: ModeTracker::default(),
            scroll: Scroll::default(),
            normal_row: None,
            scrollbar: Reveal::default(),
            selection: Selection::default(),
            touching: Touching::default(),
            pressed: None,
            wheel: Wheel::default(),
            reporter: Reporter::default(),
            link: LinkUnderMouse::default(),
            search: Search::default(),
            bar: Bar::default(),
            scrolls_at: Duration::ZERO,
            blinking: Blinking::default(),
            focused: false,
            has_cursor: false,
            replays: false,
        }
    }

    pub fn engine(&self) -> &E {
        &self.engine
    }

    // Output

    pub fn write(&mut self, output: &[u8], now: Duration) {
        let (modes, cursor) = (self.engine.modes(), self.engine.cursor());
        let (history, forgotten) = (self.engine.history(), self.engine.forgotten());
        let resets = self.engine.resets();
        // Also at the end, a person who searches looks at these rows.
        let looks_at = (self.search.found().total > 0).then(|| self.scroll.row());
        self.tracker.feed(output);
        self.engine.write(output);
        let after = self.engine.modes();
        let forgotten = self.engine.forgotten().saturating_sub(forgotten) as usize;
        if after.full_screen != modes.full_screen || self.tracker.wants_mouse() {
            self.selection.clear();
        } else {
            self.selection.forget(forgotten);
        }
        let was_reset = self.engine.resets() != resets;
        if after.full_screen != modes.full_screen || was_reset {
            self.touching.clear();
        }
        self.touching.forget(forgotten);
        if was_reset {
            self.selection.clear();
            self.scroll = Scroll::default();
            self.normal_row = None;
        } else if after.full_screen != modes.full_screen {
            let row = if after.full_screen {
                self.normal_row = Some(self.scroll.row()).filter(|row| *row < history);
                self.engine.history()
            } else {
                let last = self.engine.history();
                self.normal_row.map_or(last, |row| row.min(last))
            };
            self.scroll.show_row(row, self.extent());
        }
        // The history was erased, and not pushed out by a lot of output.
        let is_erased = history > 0 && forgotten >= history && !self.engine.is_full();
        if (is_erased || history > 0 && self.engine.history() == 0) && !after.full_screen {
            self.scroll.let_go();
        }
        let scrolled = was_reset || forgotten > 0 || self.engine.history() != history;
        if scrolled && self.scroll.follow(history, forgotten, self.extent()) {
            self.scrollbar.scrolled(now);
        }
        let is_same_screen = !was_reset && after.full_screen == modes.full_screen;
        if let Some(row) = looks_at.and_then(|row| row.checked_sub(forgotten))
            && is_same_screen
        {
            let rows = row as isize - self.scroll.row() as isize;
            self.scroll.by_rows(rows, self.extent());
        }
        if was_reset {
            self.search.unmark();
        }
        self.search.changed(forgotten, now);
        let moved = self.engine.cursor();
        if self.focused && moved.blinks != cursor.blinks {
            self.blinking.start(now);
        } else if (moved.row, moved.column) != (cursor.row, cursor.column) {
            self.blinking.show(now);
        }
    }

    /// Empties the terminal.
    pub fn clear(&mut self, now: Duration) {
        self.tracker.reset();
        self.selection.clear();
        self.touching.clear();
        self.wheel = Wheel::default();
        self.reporter = Reporter::default();
        self.scroll = Scroll::default();
        self.normal_row = None;
        self.engine.write(b"\x1bc");
        self.search.unmark();
        self.search.changed(0, now);
        self.scroll.follow(0, 0, self.extent());
        self.blinking.show(now);
    }

    /// The daemon begins to tell again what is on the screen, for this size if it says one.
    pub fn begin_replay(&mut self, size: Option<Size>, now: Duration) {
        self.replays = true;
        self.clear(now);
        if let Some(size) = size {
            self.resize(size, now);
        }
    }

    /// The size is then to be fitted to the space again.
    pub fn end_replay(&mut self) {
        self.replays = false;
    }

    /// While it does, the size is the one that the daemon said.
    pub fn is_replaying(&self) -> bool {
        self.replays
    }

    // Size

    pub fn resize(&mut self, size: Size, now: Duration) {
        let earlier = self.engine.size();
        if size == earlier {
            return;
        }
        self.touching.clear();
        // First the rows, then the columns, as in the original.
        for step in [Size::new(size.rows(), earlier.columns()), Some(size)] {
            let Some(step) = step.filter(|step| *step != self.engine.size()) else {
                continue;
            };
            let (before, forgotten) = (self.extent(), self.engine.forgotten());
            self.engine.resize(step);
            let forgotten = self.engine.forgotten().saturating_sub(forgotten) as usize;
            self.selection.forget(forgotten);
            self.search.changed(forgotten, now);
            self.scroll.resized(before, forgotten, self.extent());
        }
        if self.engine.modes().full_screen {
            // What was there before gets the same rows more or less above the screen.
            let more = earlier.rows() as isize - size.rows() as isize;
            let normal = self.normal_row.map(|row| row.saturating_add_signed(more));
            self.normal_row = normal;
        }
        // It comes back when the mouse moves.
        self.link.link = None;
        self.link.mouse = None;
        if size.rows() != earlier.rows() {
            self.selection.clear();
        }
        if self.focused {
            self.blinking.start(now);
        }
    }

    /// In points. The font changed, or the display.
    pub fn set_cell(&mut self, cell: (f64, f64)) {
        if cell != self.cell {
            let row = self.scroll.row();
            let is_as_high = cell.1 == self.cell.1;
            self.cell = cell;
            if !is_as_high {
                self.scroll.show_row(row, self.extent());
            }
        }
    }

    // What to draw

    /// Its rows are all as wide as the terminal.
    pub fn screen(&self) -> Screen {
        let (size, above) = (self.engine.size(), self.scroll.row());
        let rows = (above..above + size.rows() as usize)
            .map(|row| {
                let mut row = self.engine.row(row).unwrap_or_default();
                row.cells.resize(size.columns() as usize, Cell::default());
                row
            })
            .collect();
        Screen {
            size,
            above,
            rows,
            cursor: self.cursor_in_view(),
        }
    }

    /// `None` if it is not to be seen.
    fn cursor_in_view(&self) -> Option<Cursor> {
        if !self.has_cursor || self.engine.modes().hides_cursor {
            return None;
        }
        let cursor = self.engine.cursor();
        let row = self.engine.history() + cursor.row - self.scroll.row();
        (row < self.engine.size().rows() as usize).then_some(Cursor { row, ..cursor })
    }

    /// Where typed text goes, if that is in view: a row and a column.
    pub fn typing_place(&self) -> Option<(usize, usize)> {
        let cursor = self.engine.cursor();
        let row = self.engine.history() + cursor.row - self.scroll.row();
        let size = self.engine.size();
        let column = cursor.column.min(size.columns() as usize - 1);
        (row < size.rows() as usize).then_some((row, column))
    }

    pub fn situation(&self, now: Duration) -> drawing::Situation {
        let view = self.scroll.row()..self.scroll.row() + self.engine.size().rows() as usize;
        drawing::Situation {
            focused: self.focused,
            cursor_out: self.blinks() && self.blinking.is_out(now),
            link: self.link.link.as_ref().map_or(vec![], |link| {
                link.in_view(view.clone(), self.engine.size().columns() as usize)
            }),
            selected: match self.touching.range() {
                Some(_) => self.touching.in_view(&self.engine, view),
                None => self.selection.in_view(&self.engine, view),
            },
        }
    }

    fn blinks(&self) -> bool {
        self.engine.cursor().blinks.unwrap_or(true)
    }

    /// With how much of it is to be seen. `None` if there is nothing to scroll.
    pub fn slider(&self, now: Duration) -> Option<(Slider, f32)> {
        let slider = Slider::of(&self.scroll, self.extent())?;
        Some((slider, self.scrollbar.opacity(now)))
    }

    pub fn scroll(&self) -> &Scroll {
        &self.scroll
    }

    pub fn is_sliding(&self) -> bool {
        matches!(self.pressed, Some(Pressed::Sliding(..)))
    }

    /// Whether the scrollbar comes or goes, so that it has to be drawn all the time.
    pub fn is_fading(&self, now: Duration) -> bool {
        self.scrollbar.is_changing(now)
    }

    /// When to call [`Self::tick`] and to draw again, if nothing else happens before.
    pub fn wake_at(&self, now: Duration) -> Option<Duration> {
        let blinks = self.blinks() && self.cursor_in_view().is_some();
        let blink = self.blinking.wake_at(now).filter(|_| blinks);
        let scrolls = self.selection.scrolls();
        let scroll = scrolls.map(|_| self.scrolls_at);
        let others = [self.scrollbar.wake_at(), self.search.wake_at()];
        let times = [blink, scroll, self.touching.wake_at()];
        let times = times.into_iter().chain(others);
        times.flatten().min()
    }

    /// Lets the time do its work.
    pub fn tick(&mut self, now: Duration) {
        self.scrollbar.tick(now);
        if self.search.wake_at().is_some_and(|at| at <= now) {
            let selected = self.selected();
            let chosen = self.search.refresh(&self.engine, selected);
            self.choose(chosen);
        }
        if let Some(rows) = self.touching.scrolls(&self.touched_view(), now) {
            self.scroll_by(rows, now);
            self.touching.scrolled(&self.touched_view(), now);
        }
        if now < self.scrolls_at {
            return;
        }
        self.scrolls_at = now + scrolling::DRAG_INTERVAL;
        if let Some(rows) = self.selection.scrolls() {
            if self.scroll.by_rows(rows, self.extent()) {
                self.scrollbar.scrolled(now);
            }
            let first = self.scroll.row();
            let view = first..first + self.engine.size().rows() as usize;
            self.selection.scrolled(&self.engine, view);
        }
    }

    // Keys and text

    pub fn focus(&mut self, focused: bool, now: Duration) -> Option<String> {
        if focused == self.focused {
            return None;
        }
        self.focused = focused;
        if focused {
            self.has_cursor = true;
            self.blinking.start(now);
        } else {
            self.blinking.stop();
        }
        let reports = self.engine.modes().reports_focus && !self.replays;
        reports.then(|| if focused { "\x1b[I" } else { "\x1b[O" }.into())
    }

    /// `None` if the terminal has no use for the key.
    pub fn press_key(&mut self, press: Press, held: Held, now: Duration) -> Option<Wish> {
        let situation = keyboard::Situation {
            system: self.system,
            modes: self.input_modes(),
            held,
            has_selection: self.has_selection(),
        };
        let page = self.engine.size().rows() as isize - 1;
        Some(match keyboard::react(press, situation) {
            Reaction::Send(keys) => Wish::Send(self.typed(keys, now)),
            Reaction::SendHeld(keys) => Wish::SendHeld(keys),
            Reaction::Copy if self.has_selection() => Wish::Copy(self.selected_text()),
            Reaction::Copy => Wish::Nothing,
            Reaction::Paste => Wish::Paste,
            Reaction::Find => Wish::Find,
            Reaction::PageUp => self.turn_page(-page, now),
            Reaction::PageDown => self.turn_page(page, now),
            Reaction::SelectAll => {
                self.selection.select_all();
                Wish::Nothing
            }
            Reaction::Nothing => return None,
        })
    }

    /// What a button for a key over the keyboard sends. Nothing changes in the view.
    pub fn press_button(&self, key: Key, held: Held) -> String {
        held.send(key, self.input_modes())
    }

    /// See [`Held::send_text`].
    pub fn with_held(&self, text: String, held: Held) -> String {
        held.send_text(text, self.input_modes())
    }

    /// Text that a person typed.
    pub fn typed(&mut self, text: String, now: Duration) -> String {
        if self.has_selection() {
            self.selection.clear();
        }
        if self.scroll.to_end(self.extent()) {
            self.scrollbar.scrolled(now);
        }
        text
    }

    pub fn select_all(&mut self) {
        self.touching.clear();
        self.selection.select_all();
    }

    pub fn paste(&mut self, text: &str, now: Duration) -> String {
        let text = self.as_pasted(text);
        self.typed(text, now)
    }

    /// The same, but nothing changes in the view.
    pub fn as_pasted(&self, text: &str) -> String {
        paste::encode(text, self.input_modes())
    }

    pub fn scroll_by(&mut self, rows: isize, now: Duration) {
        if self.scroll.by_rows(rows, self.extent()) {
            self.scrollbar.scrolled(now);
        }
    }

    fn turn_page(&mut self, rows: isize, now: Duration) -> Wish {
        self.scroll_by(rows, now);
        Wish::Nothing
    }

    /// Paseo finds out by itself whether a program can tell Shift+Enter from Enter.
    fn input_modes(&self) -> InputModes {
        let Modes {
            application_cursor,
            bracketed_paste,
            ..
        } = self.engine.modes();
        InputModes {
            application_cursor,
            bracketed_paste,
            ..self.tracker.modes()
        }
    }

    // Selection

    pub fn has_selection(&self) -> bool {
        self.touching.range().is_some() || !self.selection.is_empty(&self.engine)
    }

    /// Where the selection begins and ends.
    pub fn selected(&self) -> Option<(Point, Point)> {
        self.selection.place(&self.engine)
    }

    /// So many cells from this place on.
    pub fn select(&mut self, row: usize, column: usize, cells: usize) {
        self.selection.select(Point { row, column }, cells);
    }

    pub fn selected_text(&self) -> String {
        match self.touching.range() {
            Some(_) => self.touching.text(&self.engine),
            None => self.selection.text(&self.engine),
        }
    }

    // Fingers

    fn touched_view(&self) -> touching::View {
        let size = self.engine.size();
        touching::View {
            first_row: self.scroll.row(),
            rows: size.rows() as usize,
            columns: size.columns() as usize,
            cell: self.cell,
        }
    }

    /// Whether a finger selected something, which only a finger can change.
    pub fn is_touched(&self) -> bool {
        self.touching.range().is_some()
    }

    /// For the ends of what a finger selected.
    pub fn handles(&self) -> Vec<Handle> {
        self.touching.handles(&self.touched_view())
    }

    /// A finger came down. Whether it holds a handle now.
    pub fn take_handle(&mut self, at: touching::Place) -> bool {
        self.touching.take(at, &self.touched_view())
    }

    /// A finger rests, and selects the word under it.
    pub fn rest_finger(&mut self, at: touching::Place) {
        self.selection.clear();
        let view = self.touched_view();
        self.touching.rest(&self.engine, at, &view);
    }

    pub fn move_finger(&mut self, at: touching::Place, now: Duration) {
        self.touching.go_on(at, &self.touched_view(), now);
    }

    pub fn lift_finger(&mut self) {
        self.touching.lift();
    }

    pub fn deselect(&mut self) {
        self.selection.clear();
        self.touching.clear();
    }

    // Search

    /// Selects the next match, and scrolls to it. An empty text ends the search.
    pub fn search(&mut self, text: &str, way: Way, now: Duration) {
        let selected = self.selected();
        let chosen = self.search.find(&self.engine, text, way, selected);
        self.choose(chosen);
        let (first, rows) = (self.scroll.row(), self.engine.size().rows() as usize);
        if let Some((place, _)) = chosen
            && !(first..first + rows).contains(&place.row)
        {
            let by = place.row as isize - first as isize - (rows / 2) as isize;
            self.scroll_by(by, now);
            self.place_bar();
        }
    }

    fn choose(&mut self, chosen: Option<(Point, usize)>) {
        self.deselect();
        if let Some((place, cells)) = chosen {
            self.selection.select(place, cells);
        }
        self.place_bar();
    }

    /// What was found last stays selected.
    pub fn stop_search(&mut self) {
        self.search.stop();
        self.place_bar();
    }

    pub fn found(&self) -> Found {
        self.search.found()
    }

    /// What was found and is in view.
    pub fn marks(&self) -> Vec<Mark> {
        let first = self.scroll.row();
        let view = first..first + self.engine.size().rows() as usize;
        self.search.marks(&self.engine, view)
    }

    /// `height` is that of all rows in pixels, of which a point has `scale`.
    pub fn zones(&self, height: u32, scale: f32) -> Vec<Zone> {
        self.search.zones(&self.engine, height, scale)
    }

    /// How high the bar is, and where it begins from the left, in points.
    pub fn set_bar(&mut self, height: f64, left: f64) {
        (self.bar.height, self.bar.left) = (height, left);
        self.place_bar();
    }

    /// Whether the bar has to be at the bottom, where it does not cover what is selected.
    pub fn has_low_bar(&self) -> bool {
        self.bar.is_low
    }

    /// To be called after everything that can change what is in view.
    pub fn check_bar(&mut self) {
        if self.search.is_on() && self.bar.row != self.scroll.row() {
            self.place_bar();
        }
    }

    fn place_bar(&mut self) {
        self.bar.row = self.scroll.row();
        self.bar.is_low = self.search.is_on() && self.is_selected_under_bar();
    }

    fn is_selected_under_bar(&self) -> bool {
        let Some((start, end)) = self.selected() else {
            return false;
        };
        let (width, height) = self.cell;
        let top_of = |row: usize| (row as f64 - self.scroll.row() as f64) * height;
        let right = match start.row == end.row {
            true => end.column,
            false => self.engine.size().columns() as usize,
        };
        top_of(start.row) < self.bar.height
            && top_of(end.row + 1) > 0.
            && right as f64 * width > self.bar.left
    }

    // Links

    pub fn is_on_link(&self) -> bool {
        self.link.link.is_some()
    }

    /// The mouse is over the terminal, or it has left.
    fn look_for_link(&mut self, mouse: Option<Mouse>) {
        let mouse = mouse.map(|mouse| (mouse, self.cell_under(mouse)));
        let is_same = matches!((self.link.mouse, mouse), (Some((_, a)), Some((_, b))) if a == b);
        self.link.mouse = mouse;
        if !is_same {
            self.find_link();
        }
    }

    fn find_link(&mut self) {
        let Some((_, (row, column))) = self.link.mouse else {
            self.link.link = None;
            return;
        };
        self.link.paths.look(&self.engine, row);
        let page = Link::at(&self.engine, row, column);
        self.link.link = page.or_else(|| self.link.paths.at(row, column));
    }

    /// To be called after everything that can change what is in view. A link may be gone then.
    pub fn check_link(&mut self) {
        if self.link.link.is_some() {
            let mouse = self.link.mouse.take().map(|(mouse, _)| mouse);
            self.link.paths.row = None;
            self.look_for_link(mouse);
        }
    }

    /// What looks like a path near the mouse, each time once. [`Self::know_paths`] wants to hear
    /// which of them lead somewhere.
    pub fn new_paths(&mut self) -> Option<Vec<String>> {
        let paths = &mut self.link.paths;
        std::mem::take(&mut paths.are_new).then(|| texts(&paths.all))
    }

    /// The answer about the paths of [`Self::new_paths`]. It does nothing if others are near the
    /// mouse by now.
    pub fn know_paths(&mut self, asked: &[String], leads: impl Fn(&str) -> bool) {
        if texts(&self.link.paths.all) == asked {
            self.link.paths.links = paths::links(&self.link.paths.all, leads);
            self.find_link();
        }
    }

    /// To be called when a button goes down over the terminal.
    pub fn press_link(&mut self) {
        self.link.pressed = self.link.link.clone();
    }

    /// What to open, now that the button went up over the terminal.
    pub fn release_link(&mut self, mouse: Mouse) -> Option<Goal> {
        let link = self.link.link.as_ref()?;
        let (row, column) = self.cell_under(mouse);
        let is_click = self.link.pressed.as_ref() == Some(link) && link.covers(row, column);
        let goal = match self.link.paths.links.contains(link) {
            true => Goal::Path,
            false => Goal::Page,
        };
        is_click.then(|| goal(link.address.clone()))
    }

    /// Its row, counted as by the engine, and its column. On the line between two cells, this is the
    /// first one.
    fn cell_under(&self, mouse: Mouse) -> (usize, usize) {
        let (size, (width, height)) = (self.engine.size(), self.cell);
        let nearest = |place: f64, cell: f64, count: u32| {
            ((place / cell).ceil() - 1.).clamp(0., f64::from(count - 1)) as usize
        };
        let row = self.scroll.row() + nearest(mouse.y, height, size.rows());
        (row, nearest(mouse.x, width, size.columns()))
    }

    // The mouse

    /// `width` is that of the whole terminal, with the scrollbar at its right.
    pub fn press_mouse(
        &mut self,
        button: Button,
        mouse: Mouse,
        clicks: usize,
        width: f64,
        now: Duration,
    ) -> Option<String> {
        if button == Button::Left && self.press_scrollbar(mouse, width, now) {
            return None;
        }
        self.blinking.show(now);
        let selects_anyway = self.system == System::Other && mouse.modifiers.shift;
        let reports = self.engine.modes().tracking != Tracking::Off;
        if reports && !selects_anyway {
            self.pressed = Some(Pressed::Reported);
            let report = self.report(Action::Press(button), mouse, now);
            self.press_right(button, mouse);
            return report;
        }
        let at = self.point(mouse);
        match button {
            Button::Left => {
                let begin = if mouse.modifiers.shift && !reports {
                    Begin::Extend
                } else if mouse.modifiers.alt && clicks == 1 {
                    Begin::Columns
                } else {
                    Begin::Clicks(clicks)
                };
                self.selection.press(&self.engine, at, begin);
                self.scrolls_at = now + scrolling::DRAG_INTERVAL;
                self.pressed = Some(Pressed::Selecting { since: now });
            }
            _ => self.press_right(button, mouse),
        }
        None
    }

    /// On a Mac, the right button selects the word, also if the program hears about it.
    fn press_right(&mut self, button: Button, mouse: Mouse) {
        if button == Button::Right && self.system == System::Mac {
            let at = self.point(mouse);
            self.selection.press_right(&self.engine, at);
        }
    }

    fn press_scrollbar(&mut self, mouse: Mouse, width: f64, now: Duration) -> bool {
        let extent = self.extent();
        let on_it = mouse.x >= width - Slider::WIDTH && mouse.x < width;
        let on_it = on_it && (0. ..extent.rows as f64 * extent.line).contains(&mouse.y);
        let Some(slider) = Slider::of(&self.scroll, extent).filter(|_| on_it) else {
            return false;
        };
        if !slider.is_at(mouse.y) {
            self.scroll.to(slider.place_for(mouse.y), extent);
        }
        if let Some(slider) = Slider::of(&self.scroll, extent) {
            self.pressed = Some(Pressed::Sliding(slider, mouse.y));
        }
        self.scrollbar.dragged(true, now);
        true
    }

    /// `over` if the mouse is over the terminal, and `button` if one is down.
    pub fn move_mouse(
        &mut self,
        button: Option<Button>,
        mouse: Mouse,
        over: bool,
        now: Duration,
    ) -> Option<String> {
        self.scrollbar.mouse(over, now);
        self.look_for_link(over.then_some(mouse));
        match self.pressed {
            Some(Pressed::Selecting { .. }) => {
                let speed = scrolling::speed_outside(mouse.y, self.extent());
                let at = self.point(mouse);
                self.selection.drag(&self.engine, at, speed);
                None
            }
            Some(Pressed::Sliding(slider, from)) => {
                let place = slider.dragged(mouse.y - from);
                self.scroll.to(place, self.extent());
                None
            }
            Some(Pressed::Reported) if button.is_some() => {
                self.report(Action::Move(button), mouse, now)
            }
            _ if over && button.is_none() => self.report(Action::Move(None), mouse, now),
            _ => None,
        }
    }

    pub fn release_mouse(&mut self, button: Button, mouse: Mouse, now: Duration) -> Option<String> {
        match (self.pressed, button) {
            (Some(Pressed::Reported), _) => {
                self.pressed = None;
                self.report(Action::Release(button), mouse, now)
            }
            (Some(Pressed::Sliding(..)), Button::Left) => {
                self.pressed = None;
                self.scrollbar.dragged(false, now);
                None
            }
            (Some(Pressed::Selecting { since }), Button::Left) => {
                self.pressed = None;
                self.selection.release();
                self.alt_click(mouse, since, now)
            }
            _ => None,
        }
    }

    /// A short click with Alt moves the cursor, unless the view is not at the end.
    fn alt_click(&mut self, mouse: Mouse, since: Duration, now: Duration) -> Option<String> {
        const SHORT: Duration = Duration::from_millis(500);
        let is_click = mouse.modifiers.alt
            && now.saturating_sub(since) < SHORT
            && self.selected_text().encode_utf16().count() <= 1;
        if !is_click || self.scroll.row() != self.engine.history() {
            return None;
        }
        let (row, column) = self.cell_under(mouse);
        let row = row - self.scroll.row();
        let keys = moving::keys_to(&self.engine, row, column);
        let keys = self.typed(keys, now);
        (!keys.is_empty()).then_some(keys)
    }

    pub fn turn_wheel(&mut self, turn: Turn, mouse: Mouse, now: Duration) -> Option<String> {
        let modes = self.engine.modes();
        let reports = !matches!(modes.tracking, Tracking::Off | Tracking::Presses);
        let line = self.cell.1;
        if reports {
            let action = self.wheel.turn(turn.down, mouse.modifiers, line)?;
            return self.report(action, mouse, now);
        }
        // With Shift, a wheel scrolls sideways, except on a Mac.
        let sideways = mouse.modifiers.shift && self.system == System::Other;
        let extent = self.extent();
        if !sideways && self.scroll.by_wheel(turn.up, mouse.modifiers.alt, extent) {
            self.scrollbar.scrolled(now);
            return None;
        }
        if !modes.full_screen {
            return None;
        }
        let up = self.wheel.turn(turn.down, mouse.modifiers, line)? == Action::WheelUp;
        Some(self.typed(wheel_as_arrow(up, modes.application_cursor).into(), now))
    }

    fn report(&mut self, action: Action, mouse: Mouse, now: Duration) -> Option<String> {
        let event = Event {
            action,
            place: self.place(mouse),
            modifiers: mouse.modifiers,
        };
        let modes = self.engine.modes();
        let report = self
            .reporter
            .report(event, modes.tracking, modes.encoding)?;
        Some(self.typed(report, now))
    }

    /// The cell under the mouse, or the nearest one.
    fn place(&self, mouse: Mouse) -> Place {
        let (size, (width, height)) = (self.engine.size(), self.cell);
        let x = mouse.x.min(f64::from(size.columns()) * width - 1.).max(0.);
        let y = mouse.y.min(f64::from(size.rows()) * height - 1.).max(0.);
        Place {
            column: (x / width) as u32,
            row: (y / height) as u32,
            x: x as u32,
            y: y as u32,
        }
    }

    /// The nearest place between two cells.
    fn point(&self, mouse: Mouse) -> Point {
        let size = self.engine.size();
        let column = (mouse.x / self.cell.0 + 0.5).ceil() - 1.;
        let row = (mouse.y / self.cell.1).ceil() - 1.;
        Point {
            row: self.scroll.row() + row.clamp(0., f64::from(size.rows() - 1)) as usize,
            column: column.clamp(0., f64::from(size.columns())) as usize,
        }
    }

    fn extent(&self) -> Extent {
        Extent {
            history: self.engine.history(),
            rows: self.engine.size().rows() as usize,
            line: self.cell.1,
        }
    }
}
