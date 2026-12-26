//! Finds a text in a terminal and marks where it is. Written after the search add-on of xterm.js, as
//! Paseo sets it up: capital letters do not matter, and every match is marked.

use std::ops::Range;
use std::time::Duration;

use crate::engine::Engine;
use crate::screen::{self, Row, Width};
use crate::selection::Point;

/// Where to look for the next match from what is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Also while the person types what to look for.
    Up,
    Down,
}

/// How many matches there are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Found {
    /// The one that is selected, counted from 0. `None` if there is none, or if it was not counted.
    pub chosen: Option<usize>,
    pub total: usize,
}

impl Found {
    /// No more than these are counted and marked.
    pub const MOST: usize = 20_000;
}

/// The part of a match that is in one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    /// Counted from the first one in view.
    pub row: usize,
    pub columns: Range<usize>,
    pub chosen: bool,
}

/// Marks beside the text that show where in all of it the matches are, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zone {
    pub top: i32,
    pub height: i32,
    pub chosen: bool,
}

/// A match can be out of place by some cells if it has characters that JavaScript needs more than one
/// unit for, as in the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Match {
    /// Below 0 if it is gone since then.
    row: isize,
    column: isize,
    cells: isize,
}

impl Match {
    /// The rows that it covers, and what in them.
    fn rows(self, columns: usize) -> impl Iterator<Item = (isize, Range<usize>)> {
        let (mut row, mut from) = (self.row, self.column.max(0) as usize);
        let mut cells = self.cells;
        std::iter::from_fn(move || {
            if cells <= 0 {
                return None;
            }
            let taken = (columns.saturating_sub(from) as isize).min(cells);
            let part = (row, from..from + taken.max(0) as usize);
            (row, from, cells) = (row + 1, 0, cells - taken);
            Some(part)
        })
    }
}

/// Looks for nothing at first.
#[derive(Debug, Default)]
pub struct Search {
    wanted: String,
    matches: Vec<Match>,
    /// How many rows are gone since they were found.
    gone: usize,
    chosen: Option<Match>,
    found: Found,
    /// There is nothing left of them to mark, because the terminal was reset, or shows another screen.
    are_unmarked: bool,
    /// They are on the screen that a program has for itself.
    in_full_screen: bool,
    /// What there is to search, until something changes.
    lines: Option<Lines>,
    refreshes_at: Option<Duration>,
}

/// What is to be selected: a place, and how many cells from there.
pub(crate) type Chosen = (Point, usize);

impl Search {
    /// How long nothing changes before it searches again.
    const PATIENCE: Duration = Duration::from_millis(200);

    pub fn found(&self) -> Found {
        self.found
    }

    pub fn is_on(&self) -> bool {
        !self.wanted.is_empty()
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    /// Looks for a text from what is selected now, which is not to be selected any more.
    pub(crate) fn find(
        &mut self,
        engine: &impl Engine,
        wanted: &str,
        way: Way,
        selected: Option<(Point, Point)>,
    ) -> Option<Chosen> {
        if wanted.is_empty() {
            self.stop();
            return None;
        }
        let is_same = self.wanted == wanted;
        wanted.clone_into(&mut self.wanted);
        self.go(engine, way, selected, is_same)
    }

    /// Again, after something changed.
    pub(crate) fn refresh(
        &mut self,
        engine: &impl Engine,
        selected: Option<(Point, Point)>,
    ) -> Option<Chosen> {
        self.refreshes_at = None;
        self.go(engine, Way::Up, selected, false)
    }

    fn go(
        &mut self,
        engine: &impl Engine,
        way: Way,
        selected: Option<(Point, Point)>,
        is_same: bool,
    ) -> Option<Chosen> {
        let lines = self.lines.get_or_insert_with(|| Lines::read(engine));
        let wanted = Wanted::new(&self.wanted);
        if !is_same {
            self.matches = lines.all(&wanted);
            self.gone = 0;
            self.are_unmarked = false;
            self.found.total = self.matches.len();
        }
        let full_screen = engine.modes().full_screen;
        if full_screen != self.in_full_screen {
            self.are_unmarked = is_same;
            self.in_full_screen = full_screen;
        }
        self.chosen = match way {
            Way::Up => lines.above(&wanted, selected, is_same),
            Way::Down => lines.below(&wanted, selected, is_same),
        };
        let chosen = self.chosen;
        // The original does not know where they went when rows are gone.
        let counted = chosen.filter(|chosen| chosen.cells > 0);
        let counted = counted.map(|chosen| Match {
            row: chosen.row - self.gone as isize,
            ..chosen
        });
        self.found = Found {
            chosen: self.matches.iter().position(|one| Some(*one) == counted),
            total: self.found.total,
        };
        chosen.map(|chosen| {
            let place = Point {
                row: chosen.row as usize,
                column: chosen.column.max(0) as usize,
            };
            (place, chosen.cells.max(0) as usize)
        })
    }

    /// What there is to search is another one now, and its first rows are gone.
    pub(crate) fn changed(&mut self, forgotten: usize, now: Duration) {
        self.lines = None;
        if !self.is_on() {
            return;
        }
        self.refreshes_at = Some(now + Self::PATIENCE);
        self.gone += forgotten;
        for one in self.matches.iter_mut().chain(&mut self.chosen) {
            one.row -= forgotten as isize;
        }
    }

    /// Nothing is left of what was marked. It still counts until it searches again, as in the original.
    pub(crate) fn unmark(&mut self) {
        self.are_unmarked = true;
        self.chosen = None;
    }

    pub fn wake_at(&self) -> Option<Duration> {
        self.refreshes_at
    }

    /// What to mark in these rows. The chosen one is the last.
    pub(crate) fn marks(&self, engine: &impl Engine, view: Range<usize>) -> Vec<Mark> {
        if !self.shows(engine) {
            return vec![];
        }
        let columns = engine.size().columns() as usize;
        let in_view = |one: &Match, chosen: bool| {
            let marks = one.rows(columns).filter_map(|(row, columns)| {
                let row = usize::try_from(row).ok()?;
                (view.contains(&row) && !columns.is_empty()).then(|| Mark {
                    row: row - view.start,
                    columns,
                    chosen,
                })
            });
            marks.collect::<Vec<_>>()
        };
        let all = self.marked().iter().flat_map(|one| in_view(one, false));
        all.chain(self.chosen.iter().flat_map(|one| in_view(one, true)))
            .collect()
    }

    fn marked(&self) -> &[Match] {
        if self.are_unmarked {
            return &[];
        }
        &self.matches
    }

    /// A program with a screen of its own has no marks, and neither has what was there before it.
    fn shows(&self, engine: &impl Engine) -> bool {
        !self.in_full_screen && !engine.modes().full_screen
    }

    /// `height` is that of the terminal in pixels, of which a point has `scale`.
    pub(crate) fn zones(&self, engine: &impl Engine, height: u32, scale: f32) -> Vec<Zone> {
        if !self.shows(engine) || height < 2 {
            return vec![];
        }
        let columns = engine.size().columns() as usize;
        let all = (engine.history() + engine.size().rows() as usize) as f64;
        let (height, scale) = (f64::from(height), f64::from(scale));
        let least = ((height / all).clamp(6., 12.) * scale).round();
        // Matches that are as near as this get one zone.
        let near = (all / (height - 1.) * least).floor() as usize;
        let rows_of = |one: &Match| {
            let rows = one.rows(columns).map(|(row, _)| row);
            let rows = rows.filter_map(|row| usize::try_from(row).ok());
            rows.collect::<Vec<_>>()
        };
        let mut rows: Vec<_> = self.marked().iter().flat_map(rows_of).collect();
        rows.sort_unstable();
        rows.dedup();
        // The chosen one has none of its own where there is one already.
        let chosen = self.chosen.iter().flat_map(rows_of);
        let chosen: Vec<_> = chosen
            .filter(|row| rows.binary_search(row).is_err())
            .collect();
        let mut marked: Vec<_> = rows.into_iter().map(|row| (row, false)).collect();
        marked.extend(chosen.into_iter().map(|row| (row, true)));
        marked.sort_unstable();
        let mut zones: Vec<(usize, usize, bool)> = vec![];
        for (row, chosen) in marked {
            // The rows come in their order, so only the last zone can be near.
            let last = zones.iter_mut().rfind(|zone| zone.2 == chosen);
            match last.filter(|zone| row <= zone.1 + near) {
                Some(zone) => zone.1 = row,
                None => zones.push((row, row, chosen)),
            }
        }
        // As JavaScript rounds.
        let round = |length: f64| (length + 0.5).floor() as i32;
        let part = |rows: usize| (height - 1.) * (rows as f64 / all);
        let zone = |(first, last, chosen): (usize, usize, bool)| Zone {
            top: round(part(first) - least / 2.),
            height: round(part(last - first) + least),
            chosen,
        };
        zones.into_iter().map(zone).collect()
    }
}

/// What to look for, as JavaScript sees it.
struct Wanted {
    small: Vec<u16>,
    /// Before its capital letters became small ones, which can make it longer.
    length: usize,
}

impl Wanted {
    fn new(text: &str) -> Self {
        Self {
            small: text.to_lowercase().encode_utf16().collect(),
            length: text.encode_utf16().count(),
        }
    }
}

/// All text of a terminal.
#[derive(Debug)]
struct Lines {
    columns: usize,
    lines: Vec<Line>,
    rows: Vec<Place>,
    /// The first row comes again after the last one, and the last one before the first.
    ///
    /// The original keeps its rows in a ring. When it is full, a line whose beginning is gone goes on
    /// after the last line, so that both are searched as one.
    is_ring: bool,
}

/// Where the text of a row is.
#[derive(Debug, Clone, Copy)]
struct Place {
    line: usize,
    /// How many rows the line has before this one.
    above: usize,
}

/// One line, which can take several rows.
#[derive(Debug, Default)]
struct Line {
    /// In small letters, and in units of JavaScript.
    text: Vec<u16>,
    /// Where each of its rows begins in the text.
    starts: Vec<usize>,
    /// How much text there is before each cell, and at last before the end.
    before: Vec<usize>,
    cells: Vec<Cell>,
}

#[derive(Debug, Clone, Copy)]
struct Cell {
    units: usize,
    is_rest: bool,
}

impl Lines {
    fn read(engine: &impl Engine) -> Self {
        let columns = engine.size().columns() as usize;
        let count = engine.history() + engine.size().rows() as usize;
        let rows: Vec<Row> = (0..count)
            .map(|row| engine.row(row).unwrap_or_default())
            .collect();
        // The rows of a line whose beginning is gone.
        let cut = rows.iter().take_while(|row| row.continues).count();
        // The original would never end if there were nothing else.
        let is_ring = engine.is_full() && cut < count;
        let mut lines = vec![];
        let mut places = vec![Place { line: 0, above: 0 }; count];
        let mut first = cut;
        while first < count {
            let goes_on = |row: &&Row| row.continues;
            let more = rows[first + 1..].iter().take_while(goes_on).count();
            let end = first + 1 + more;
            let cut = if end == count && is_ring { cut } else { 0 };
            for (above, row) in (first..end).chain(0..cut).enumerate() {
                let line = lines.len();
                places[row] = Place { line, above };
            }
            let parts: Vec<_> = rows[first..end].iter().chain(&rows[..cut]).collect();
            lines.push(Line::of(&parts, columns));
            first = end;
        }
        if !is_ring && cut > 0 {
            // Nothing is found there.
            places[..cut].fill(Place {
                line: lines.len(),
                above: 0,
            });
            lines.push(Line {
                before: vec![0],
                ..Line::default()
            });
        }
        Self {
            columns,
            lines,
            rows: places,
            is_ring,
        }
    }

    fn place(&self, row: isize) -> Option<Place> {
        let row = match self.is_ring {
            true => row.rem_euclid(self.rows.len() as isize),
            false => row,
        };
        self.rows.get(usize::try_from(row).ok()?).copied()
    }

    /// Whether the line of this row began above. For the original, also if that is gone.
    fn continues(&self, row: isize) -> bool {
        self.place(row)
            .is_some_and(|place| place.above > 0 || self.lines[place.line].cells.is_empty())
    }

    /// Every match from the top down.
    fn all(&self, wanted: &Wanted) -> Vec<Match> {
        let mut all: Vec<Match> = vec![];
        let mut next = self.from(wanted, 0, 0);
        while let Some(one) = next {
            let is_new = all
                .last()
                .is_none_or(|last| (last.row, last.column) != (one.row, one.column));
            if !is_new || all.len() >= Found::MOST {
                break;
            }
            all.push(one);
            let in_row = one.column + (wanted.length as isize) < self.columns as isize;
            next = match in_row {
                true => self.from(wanted, one.row, one.column + 1),
                false => self.from(wanted, one.row + 1, 0),
            };
        }
        all
    }

    /// The next one from a place on.
    fn from(&self, wanted: &Wanted, row: isize, column: isize) -> Option<Match> {
        let first = self.after(wanted, row, column);
        first.or_else(|| self.first_in(wanted, row + 1..self.rows.len() as isize))
    }

    fn first_in(&self, wanted: &Wanted, rows: Range<isize>) -> Option<Match> {
        // What goes on in a row was searched with the row above.
        let mut rows = rows.filter(|row| *row == 0 || !self.continues(*row));
        rows.find_map(|row| self.after(wanted, row, 0))
    }

    fn below(
        &self,
        wanted: &Wanted,
        selected: Option<(Point, Point)>,
        is_same: bool,
    ) -> Option<Match> {
        let place = match selected {
            None => Point { row: 0, column: 0 },
            Some((_, end)) if is_same => end,
            Some((start, _)) => start,
        };
        let row = place.row as isize;
        self.from(wanted, row, place.column as isize)
            .or_else(|| self.first_in(wanted, 0..row))
            .or_else(|| self.after(wanted, selected?.0.row as isize, 0))
    }

    fn above(
        &self,
        wanted: &Wanted,
        selected: Option<(Point, Point)>,
        is_same: bool,
    ) -> Option<Match> {
        let last = self.rows.len() - 1;
        let mut place = Point {
            row: last,
            column: self.columns,
        };
        if let Some((start, end)) = selected {
            place = start;
            if !is_same {
                // While the person types, the match stays where it is if it can.
                let here = self.after(wanted, start.row as isize, start.column as isize);
                if here.is_some() {
                    return here;
                }
                place = end;
            }
        }
        let (last, row) = (last as isize, place.row as isize);
        let mut column = place.column;
        if let Some(found) = self.before(wanted, row, &mut column) {
            return Some(found);
        }
        column = column.max(self.columns);
        let mut above = (0..row).rev();
        above
            .find_map(|row| self.before(wanted, row, &mut column))
            .or_else(|| {
                let mut rest = (row..=last).rev().filter(|_| row != last);
                rest.find_map(|row| self.before(wanted, row, &mut column))
            })
    }

    /// The first one in the line of this row, from the column on.
    fn after(&self, wanted: &Wanted, row: isize, column: isize) -> Option<Match> {
        let place = self.place(row)?;
        let line = &self.lines[place.line];
        let column = column + (place.above * self.columns) as isize;
        let from = line.before[(column.max(0) as usize).min(line.cells.len())];
        let at = line
            .text
            .get(from..)?
            .windows(wanted.small.len())
            .position(|part| part == wanted.small)?;
        Some(self.at(row - place.above as isize, line, from + at, wanted.length))
    }

    /// The last one in the line that begins in this row, before the column. If the line does not begin
    /// here, the column gets one that means the same place in the row above.
    fn before(&self, wanted: &Wanted, row: isize, column: &mut usize) -> Option<Match> {
        if self.continues(row) {
            *column += self.columns;
            return None;
        }
        let line = &self.lines[self.place(row)?.line];
        let end = line.before[(*column).min(line.cells.len())].min(line.text.len());
        let at = line.text[..end]
            .windows(wanted.small.len())
            .rposition(|part| part == wanted.small)?;
        Some(self.at(row, line, at, wanted.length))
    }

    /// Where these units of the line are that begins in this row.
    fn at(&self, row: isize, line: &Line, unit: usize, length: usize) -> Match {
        let row_of = |unit: usize| line.starts.iter().rposition(|start| *start <= unit);
        // The first row begins at 0.
        let first = row_of(unit).unwrap_or_default();
        let last = row_of(unit + length).unwrap_or_default();
        let column = self.cells(line, first, unit - line.starts[first]);
        let end = self.cells(line, last, unit + length - line.starts[last]);
        Match {
            row: row + first as isize,
            column,
            cells: end - column + (self.columns * (last - first)) as isize,
        }
    }

    /// How many cells of a row so many units take.
    fn cells(&self, line: &Line, row: usize, units: usize) -> isize {
        let row = &line.cells[row * self.columns..][..self.columns];
        let mut end = units as isize;
        for (column, cell) in row.iter().enumerate() {
            if column as isize >= end {
                break;
            }
            end -= cell.units.saturating_sub(1) as isize;
            end += isize::from(row.get(column + 1).is_some_and(|next| next.is_rest));
        }
        end
    }
}

impl Line {
    fn of(rows: &[&Row], columns: usize) -> Self {
        let mut line = Self {
            before: vec![0],
            ..Self::default()
        };
        let mut text = String::new();
        let mut units = 0;
        for (index, row) in rows.iter().enumerate() {
            let end = match rows.get(index + 1) {
                // A wide character that did not fit left a cell empty.
                Some(next) if is_left_over(row, next, columns) => columns - 1,
                Some(_) => columns,
                None => row.written(),
            };
            let part = row.text(0..end);
            line.starts.push(units);
            units += part.encode_utf16().count();
            text.push_str(&part);
            for column in 0..columns {
                line.add(row.cells.get(column));
            }
        }
        line.text = text.to_lowercase().encode_utf16().collect();
        line
    }

    fn add(&mut self, cell: Option<&screen::Cell>) {
        let cell = Cell {
            units: cell.map_or(0, |cell| cell.text.units()),
            is_rest: cell.is_some_and(|cell| cell.width == Width::Rest),
        };
        let units = if cell.is_rest { 0 } else { cell.units.max(1) };
        self.before.push(self.before[self.cells.len()] + units);
        self.cells.push(cell);
    }
}

fn is_left_over(row: &Row, next: &Row, columns: usize) -> bool {
    let last = row.cells.get(columns - 1);
    let is_empty = last.is_none_or(|cell| cell.text.units() == 0 && cell.width == Width::Narrow);
    is_empty && (next.cells.first()).is_some_and(|cell| cell.width == Width::Wide)
}
