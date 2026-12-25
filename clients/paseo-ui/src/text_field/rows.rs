//! Where each character of a field is on the screen, as rows from the top left of its text.

use std::ops::Range;

use gpui::{Bounds, Pixels, Point, SharedString, TextRun, Window, WrappedLine, point, px, size};

/// A place in the text. Between two rows of one long line it is at the end of the first as well as
/// at the start of the second.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Spot {
    pub(super) at: usize,
    /// It is the end of the first.
    pub(super) ends_row: bool,
}

struct Row {
    range: Range<usize>,
    /// Its line among those between line breaks.
    line: usize,
    /// How far into the line it starts.
    start: Pixels,
    /// The same line goes on below.
    goes_on: bool,
}

pub(super) struct Rows {
    pub(super) lines: Vec<WrappedLine>,
    rows: Vec<Row>,
    pub(super) row_height: Pixels,
    pub(super) width: Pixels,
}

/// What a selected line break takes, because it has no width itself.
const BREAK: Pixels = px(4.);

impl Rows {
    /// Lays text out, in rows of at most `width` if there is one.
    pub(super) fn new(
        text: SharedString,
        runs: &[TextRun],
        font_size: Pixels,
        row_height: Pixels,
        width: Option<Pixels>,
        window: &Window,
    ) -> Self {
        let shaped = window
            .text_system()
            .shape_text(text, font_size, runs, width, None);
        let lines: Vec<_> = shaped.unwrap_or_default().into_iter().collect();
        let mut rows = Vec::new();
        let mut from = 0;
        for (index, line) in lines.iter().enumerate() {
            let breaks = line.wrap_boundaries().iter().map(|boundary| {
                let glyph = &line.runs()[boundary.run_ix].glyphs[boundary.glyph_ix];
                (glyph.index, glyph.position.x)
            });
            let mut start = (0, px(0.));
            for next in breaks {
                rows.push(Row {
                    range: from + start.0..from + next.0,
                    line: index,
                    start: start.1,
                    goes_on: true,
                });
                start = next;
            }
            rows.push(Row {
                range: from + start.0..from + line.len(),
                line: index,
                start: start.1,
                goes_on: false,
            });
            from += line.len() + 1;
        }
        let width = lines.iter().map(|line| line.width());
        let width = width.fold(px(0.), Pixels::max);
        Self {
            lines,
            rows,
            row_height,
            width,
        }
    }

    pub(super) fn count(&self) -> usize {
        self.rows.len()
    }

    pub(super) fn height(&self) -> Pixels {
        self.row_height * self.count() as f32
    }

    pub(super) fn row_of(&self, spot: Spot) -> usize {
        let after = self.rows.partition_point(|row| row.range.start <= spot.at);
        let row = after.saturating_sub(1);
        let is_break = row > 0 && self.rows[row - 1].goes_on && self.start_of(row) == spot.at;
        if spot.ends_row && is_break {
            row - 1
        } else {
            row
        }
    }

    fn start_of(&self, row: usize) -> usize {
        self.rows[row].range.start
    }

    /// The top left of the caret.
    pub(super) fn place_of(&self, spot: Spot) -> Point<Pixels> {
        let row = self.row_of(spot);
        let top = self.row_height * row as f32;
        point(self.x_in(row, spot.at), top)
    }

    fn x_in(&self, row: usize, at: usize) -> Pixels {
        let Some(row) = self.rows.get(row) else {
            return px(0.);
        };
        let line = &self.lines[row.line];
        let line_start = self.line_start(row.line);
        let within = at.clamp(row.range.start, row.range.end) - line_start;
        line.unwrapped_layout.x_for_index(within) - row.start
    }

    fn line_start(&self, line: usize) -> usize {
        let row = self.rows.partition_point(|row| row.line < line);
        self.start_of(row)
    }

    /// The place in a row that is closest to `x`.
    pub(super) fn spot_in(&self, row: usize, x: Pixels) -> Spot {
        let Some(row) = self.rows.get(row.min(self.count().saturating_sub(1))) else {
            return Spot::default();
        };
        let line = &self.lines[row.line];
        let within = line.unwrapped_layout.closest_index_for_x(x + row.start);
        let at = (self.line_start(row.line) + within).clamp(row.range.start, row.range.end);
        Spot {
            at,
            ends_row: row.goes_on && at == row.range.end,
        }
    }

    /// The place that is closest to a point.
    pub(super) fn spot_at(&self, place: Point<Pixels>) -> Spot {
        let row = (place.y / self.row_height).max(0.) as usize;
        self.spot_in(row, place.x)
    }

    /// The first or the last place of a row.
    pub(super) fn edge(&self, row: usize, is_end: bool) -> Spot {
        let Some(row) = self.rows.get(row) else {
            return Spot::default();
        };
        if is_end {
            Spot {
                at: row.range.end,
                ends_row: row.goes_on,
            }
        } else {
            Spot {
                at: row.range.start,
                ends_row: false,
            }
        }
    }

    /// What a selection covers, one part for each row.
    pub(super) fn covered(&self, range: &Range<usize>) -> Vec<Bounds<Pixels>> {
        if range.is_empty() {
            return Vec::new();
        }
        let last = self.row_of(Spot {
            at: range.end,
            ends_row: true,
        });
        let first = self.row_of(Spot {
            at: range.start,
            ends_row: false,
        });
        let parts = (first..=last).map(|index| {
            let row = &self.rows[index];
            let left = self.x_in(index, range.start);
            let mut right = self.x_in(index, range.end);
            if !row.goes_on && range.end > row.range.end {
                right += BREAK;
            }
            let top = self.row_height * index as f32;
            Bounds::new(point(left, top), size(right - left, self.row_height))
        });
        parts.collect()
    }
}
