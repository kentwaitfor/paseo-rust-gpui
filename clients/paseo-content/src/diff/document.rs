//! Where every file and every line is.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use super::anchor::{Anchor, Held};
use super::fragments::{self, Fragment};
use super::lines::{self, Cells};
use super::rooms::Rooms;
use super::shaping::Ruler;
use super::{Body, File, Hunk, Piece, Side, Spot};
use crate::changes::Kind;

/// The height of the bar with a file's name.
pub const HEADER: f64 = 30.;
/// Below the lines of a file.
pub const BORDER: f64 = 1.;
/// Between a line's number and its text.
pub const PADDING: f64 = 8.;
/// Above and below the words that stand in place of lines.
const AROUND_STATUS: f64 = 24.;
const MISSING_HEADER: &str = "@@";
/// How many letters a tab counts for in a guess.
const GUESSED_TAB: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrangement {
    Unified,
    Split,
}

/// What the places of the lines depend on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    pub arrangement: Arrangement,
    pub wraps: bool,
    pub width: f64,
    pub size: f64,
    pub line_height: f64,
}

/// A line of a file's changes, as it is on one side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineId {
    pub hunk: usize,
    pub line: usize,
    pub side: Side,
}

/// A stretch of the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub top: f64,
    pub height: f64,
}

impl Stretch {
    fn meets(self, top: f64, bottom: f64) -> bool {
        top < self.top + self.height && bottom > self.top
    }
}

/// The part of the page that is measured when so much of it is in sight. It changes only now and then while somebody
/// scrolls.
pub fn window_at(scroll: f64, view: f64) -> Stretch {
    let step = (view * 2.).max(1.);
    let top = (scroll.max(0.) / step).floor() * step;
    Stretch {
        top: (top - view * 2.).max(0.),
        height: view * 5.,
    }
}

/// A text in a row.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub kind: Kind,
    pub id: LineId,
    pub number: Option<u64>,
    extent: Extent,
}

#[derive(Debug, Clone, PartialEq)]
enum Extent {
    /// Nobody was near it yet. Its height is that of so many letters to a line, if it wraps.
    Guessed(Option<usize>),
    Measured(Vec<Fragment>),
}

impl Cell {
    pub(super) fn new(kind: Kind, id: LineId, number: Option<u64>) -> Self {
        Self {
            kind,
            id,
            number,
            extent: Extent::Guessed(None),
        }
    }

    pub fn text<'a>(&self, file: &'a File) -> &'a str {
        let Body::Hunks(hunks) = &file.body else {
            return "";
        };
        match hunks[self.id.hunk].lines.get(self.id.line) {
            Some(line) if self.kind != Kind::Header || line.kind == Kind::Header => &line.text,
            _ => MISSING_HEADER,
        }
    }

    /// What each piece of the text is. There are none if nobody knows.
    pub fn pieces<'a>(&self, file: &'a File) -> &'a [Piece] {
        let Body::Hunks(hunks) = &file.body else {
            return &[];
        };
        let line = hunks[self.id.hunk].lines.get(self.id.line);
        line.map_or(&[], |line| &line.pieces)
    }

    /// The parts that stand below each other. There are none before the cell is measured.
    pub fn fragments(&self) -> &[Fragment] {
        match &self.extent {
            Extent::Guessed(_) => &[],
            Extent::Measured(fragments) => fragments,
        }
    }

    fn is_measured(&self) -> bool {
        matches!(self.extent, Extent::Measured(_))
    }

    fn line_count(&self, text: &str) -> usize {
        match &self.extent {
            Extent::Guessed(Some(letters)) => guessed_letters(text).div_ceil(*letters),
            Extent::Guessed(None) => 1,
            Extent::Measured(fragments) => fragments.len(),
        }
        .max(1)
    }

    /// Where in the text the part starts that is so many lines below the first, or the last one if there are fewer.
    pub(super) fn start_of(&self, line: usize, text: &str) -> (usize, usize) {
        let line = line.min(self.line_count(text) - 1);
        let start = match &self.extent {
            Extent::Measured(fragments) => fragments[line].range.start,
            Extent::Guessed(None) => 0,
            Extent::Guessed(Some(letters)) => {
                let mut before = 0;
                let past = text.char_indices().find(|(_, c)| {
                    let is_past = before >= line * letters;
                    before += guessed_width(*c);
                    is_past
                });
                past.map_or(text.len(), |(at, _)| at)
            }
        };
        (line, start)
    }

    /// How many lines below the first a place in the text is.
    pub(super) fn line_of(&self, at: usize, text: &str) -> usize {
        match &self.extent {
            Extent::Measured(fragments) => fragments
                .iter()
                .position(|fragment| fragment.range.contains(&at))
                .unwrap_or(fragments.len() - 1),
            Extent::Guessed(None) => 0,
            Extent::Guessed(Some(letters)) => {
                let line = guessed_letters(&text[..at.min(text.len())]) / letters;
                line.min(self.line_count(text) - 1)
            }
        }
    }
}

pub(crate) fn guessed_letters(text: &str) -> usize {
    text.chars().map(guessed_width).sum()
}

fn guessed_width(c: char) -> usize {
    if c == '\t' {
        GUESSED_TAB
    } else {
        c.len_utf16()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// How far it is below the file's header.
    pub top: f64,
    /// With the room below its text.
    pub height: f64,
    /// How much of the height is that room.
    pub room: f64,
    pub content: Content,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Cells(Cells<Cell>),
    /// The file has no lines to show, as its body tells.
    Status,
}

impl Row {
    pub fn text_height(&self) -> f64 {
        self.height - self.room
    }

    pub fn cells(&self) -> Option<&Cells<Cell>> {
        match &self.content {
            Content::Cells(cells) => Some(cells),
            Content::Status => None,
        }
    }

    fn is_measured(&self) -> bool {
        self.cells()
            .is_none_or(|cells| cells.iter().any(|(_, cell)| cell.is_measured()))
    }

    fn has(&self, id: LineId) -> bool {
        self.cells()
            .is_some_and(|cells| cells.iter().any(|(_, cell)| cell.id == id))
    }
}

/// A file on the page.
#[derive(Debug, Clone)]
pub struct Section {
    pub file: Arc<File>,
    pub is_collapsed: bool,
    pub top: f64,
    /// Up to the line after the numbers.
    pub gutter: f64,
    /// Also while it is collapsed.
    pub rows: Vec<Row>,
    /// How much wider the longest line is than its room.
    overflow: f64,
}

impl Section {
    fn new(file: Arc<File>, setting: &Setting, ruler: &impl Ruler) -> Self {
        let hunks: &[Hunk] = match &file.body {
            Body::Hunks(hunks) => hunks,
            Body::Binary | Body::TooLarge => &[],
        };
        let ends = hunks.iter().flat_map(|hunk| [hunk.old, hunk.new]);
        let highest = ends.map(|span| span.start + span.count).max().unwrap_or(0);
        let digits = highest.to_string().len().max(2);
        let gutter = digits as f64 * (setting.size * 0.62).ceil() + 12.;
        let mut top = 0.;
        let mut row = |height: f64, content| {
            let row = Row {
                top,
                height,
                room: 0.,
                content,
            };
            top += height;
            row
        };
        let rows = match file.body {
            Body::Binary | Body::TooLarge => {
                vec![row(setting.line_height + AROUND_STATUS, Content::Status)]
            }
            Body::Hunks(_) => {
                let cells = match setting.arrangement {
                    Arrangement::Unified => lines::unified(hunks),
                    Arrangement::Split => lines::split(hunks),
                };
                let letter = if setting.wraps { ruler.width("M") } else { 0. };
                let rows = cells.into_iter().map(|mut cells| {
                    if setting.wraps {
                        let room = setting.width / cells.count() as f64 - gutter - 2. * PADDING;
                        let letters = (room / letter).floor().max(1.) as usize;
                        for cell in cells.iter_mut() {
                            cell.extent = Extent::Guessed(Some(letters));
                        }
                    }
                    let height = height(&cells, &file, setting);
                    row(height, Content::Cells(cells))
                });
                rows.collect()
            }
        };
        Self {
            file,
            is_collapsed: false,
            top: 0.,
            gutter,
            rows,
            overflow: 0.,
        }
    }

    /// The line that a cell shows, if it has a number.
    pub fn spot(&self, cell: &Cell) -> Option<Spot> {
        Some(Spot {
            path: self.file.path.clone(),
            side: cell.id.side,
            number: cell.number?,
        })
    }

    /// The rows are where they belong once the page is settled.
    fn make_room(&mut self, rooms: &Rooms) {
        for row in &mut self.rows {
            let below = row.cells().into_iter().flat_map(|cells| cells.iter());
            let below = below
                .filter_map(|(_, cell)| rooms.below(&self.file.path, cell.id.side, cell.number?));
            let room = below.fold(0., f64::max);
            row.height += room - row.room;
            row.room = room;
        }
    }

    /// Where its lines start.
    pub fn body(&self) -> f64 {
        self.top + HEADER
    }

    /// With the line below it.
    pub fn height(&self) -> f64 {
        if self.is_collapsed {
            return HEADER;
        }
        let rows = self.rows.last().map_or(0., |row| row.top + row.height);
        HEADER + rows + BORDER
    }

    pub fn bottom(&self) -> f64 {
        self.top + self.height()
    }

    /// The rows that are shown.
    pub fn shown_rows(&self) -> &[Row] {
        if self.is_collapsed { &[] } else { &self.rows }
    }

    /// The rows that a stretch of the page meets.
    pub fn rows_in(&self, stretch: Stretch) -> Range<usize> {
        let top = stretch.top - self.body();
        let rows = self.shown_rows();
        let start = rows.partition_point(|row| row.top + row.height <= top);
        let count = rows[start..].partition_point(|row| row.top < top + stretch.height);
        start..start + count
    }

    /// How far its lines can be scrolled sideways.
    pub fn overflow(&self) -> f64 {
        if self.is_collapsed { 0. } else { self.overflow }
    }

    fn settle(
        &mut self,
        setting: &Setting,
        window: Stretch,
        anchor: Option<LineId>,
        ruler: &impl Ruler,
    ) {
        let body = self.body();
        let measures_width = !setting.wraps
            && window.meets(self.top, self.bottom())
            && !self.rows.iter().any(Row::is_measured);
        let mut top = 0.;
        let mut overflow = 0_f64;
        for row in &mut self.rows {
            row.top = top;
            let is_near = window.meets(body + top, body + top + row.height)
                || anchor.is_some_and(|id| row.has(id));
            if let Content::Cells(cells) = &mut row.content {
                let room = setting.width / cells.count() as f64 - self.gutter - 2. * PADDING;
                if is_near && cells.iter().any(|(_, cell)| !cell.is_measured()) {
                    let room = setting.wraps.then(|| room.max(ruler.width("M")));
                    for cell in cells.iter_mut() {
                        let text = cell.text(&self.file);
                        cell.extent = Extent::Measured(fragments::fragments(text, room, ruler));
                    }
                    row.height = height(cells, &self.file, setting) + row.room;
                }
                if measures_width {
                    let widths = cells.iter().map(|(_, cell)| match &cell.extent {
                        Extent::Measured(fragments) => fragments[0].width,
                        Extent::Guessed(_) => ruler.width(&fragments::shown(cell.text(&self.file))),
                    });
                    overflow = widths.map(|width| width - room).fold(overflow, f64::max);
                }
            }
            top += row.height;
        }
        if measures_width {
            self.overflow = overflow;
        }
    }
}

fn height(cells: &Cells<Cell>, file: &File, setting: &Setting) -> f64 {
    let lines = cells
        .iter()
        .map(|(_, cell)| cell.line_count(cell.text(file)));
    lines.max().unwrap_or(1) as f64 * setting.line_height
}

/// All files, one below the other.
#[derive(Debug, Clone)]
pub struct Document {
    pub(super) setting: Setting,
    sections: Vec<Section>,
}

impl Document {
    /// `collapsed` has the paths of files whose lines are hidden. What did not change since `before` is taken from it.
    pub fn new(
        files: &[Arc<File>],
        collapsed: &HashSet<String>,
        setting: Setting,
        ruler: &impl Ruler,
        before: Option<Self>,
    ) -> Self {
        let before = before.filter(|before| before.setting == setting);
        let mut before: Vec<Option<Section>> = before
            .into_iter()
            .flat_map(|before| before.sections)
            .map(Some)
            .collect();
        let mut top = 0.;
        let sections = files.iter().enumerate().map(|(at, file)| {
            let is_same = |section: &Option<Section>| {
                section.as_ref().is_some_and(|section| {
                    Arc::ptr_eq(&section.file, file) || section.file == *file
                })
            };
            // Most files stay where they are.
            let same = if before.get(at).is_some_and(is_same) {
                Some(at)
            } else {
                before.iter().position(is_same)
            };
            let kept = same.and_then(|at| before[at].take());
            let mut section = kept.unwrap_or_else(|| Section::new(file.clone(), &setting, ruler));
            section.is_collapsed = collapsed.contains(&file.path);
            section.top = top;
            top = section.bottom();
            section
        });
        Self {
            sections: sections.collect(),
            setting,
        }
    }

    /// Keeps room below lines. After this, the page has to be settled.
    pub fn make_room(&mut self, rooms: &Rooms) {
        for section in &mut self.sections {
            section.make_room(rooms);
        }
    }

    /// Measures what is in the window, and the line at the anchor. The guesses in it are replaced, so that lines further
    /// down may move.
    pub fn settle(&mut self, window: Stretch, anchor: Option<&Anchor>, ruler: &impl Ruler) {
        let mut top = 0.;
        for section in &mut self.sections {
            section.top = top;
            if !section.is_collapsed {
                let anchor = anchor.and_then(|anchor| anchor.line_in(&section.file.path));
                section.settle(&self.setting, window, anchor, ruler);
            }
            top = section.bottom();
        }
    }

    /// Measures what is around the place that the page is scrolled to, and moves the page if that moves its lines.
    /// `held` is what it was like before it changed.
    pub fn settle_at(
        &mut self,
        scroll: &mut f64,
        view: f64,
        held: Option<Held>,
        ruler: &impl Ruler,
    ) {
        let mut held = held;
        loop {
            let window = window_at(*scroll, view);
            let anchor = held.as_ref().and_then(|held| held.anchor.as_ref());
            self.settle(window, anchor, ruler);
            if let Some(held) = &held {
                *scroll = self.scroll_after(held);
            }
            if window_at(*scroll, view) == window {
                return;
            }
            held = Some(self.hold(*scroll));
        }
    }

    pub fn setting(&self) -> &Setting {
        &self.setting
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub fn height(&self) -> f64 {
        self.sections.last().map_or(0., Section::bottom)
    }

    /// The file at a place of the page, or the first one if the place is above it.
    pub fn section_at(&self, y: f64) -> Option<usize> {
        let at = self
            .sections
            .partition_point(|section| section.bottom() <= y);
        (at < self.sections.len()).then_some(at)
    }

    /// The files that a stretch of the page meets.
    pub fn sections_in(&self, stretch: Stretch) -> Range<usize> {
        let bottom = stretch.top + stretch.height;
        let start = self
            .sections
            .partition_point(|section| section.bottom() <= stretch.top);
        let count = self.sections[start..].partition_point(|section| section.top < bottom);
        start..start + count
    }

    /// Where the header of a file is while the page is scrolled so far. It stays at the top of the window as long as
    /// the file is there.
    pub fn header_top(&self, section: usize, scroll: f64) -> f64 {
        let section = &self.sections[section];
        section.top.max(scroll.min(section.bottom() - HEADER))
    }

    pub fn column_width(&self, cells: &Cells<Cell>) -> f64 {
        self.setting.width / cells.count() as f64
    }
}
