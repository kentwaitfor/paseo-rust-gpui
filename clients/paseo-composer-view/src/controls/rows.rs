//! Rows in a list that scrolls, with headings between them. Only those in view are drawn, because a
//! provider can have hundreds of models.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{AnyElement, Div, Pixels, ScrollHandle, Stateful, Window, div, point, px};
use paseo_composer::models::{Heading, Pane};
use paseo_ui::names::{Name, Named};

use super::models::ROW;

pub(super) const HEADING: Pixels = px(32.);

/// Where everything in a list is. A line is a row or a heading.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Places {
    rows: usize,
    /// The lines that are headings.
    headings: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Row(usize),
    Heading(usize),
}

impl Places {
    fn of(pane: &Pane) -> Self {
        let headings = pane.headings().into_iter().enumerate();
        Self {
            rows: pane.items().len(),
            headings: headings.map(|(before, (row, _))| row + before).collect(),
        }
    }

    const fn count(&self) -> usize {
        self.rows + self.headings.len()
    }

    /// How many headings are before a line.
    fn headings_before(&self, line: usize) -> usize {
        self.headings.iter().filter(|own| **own < line).count()
    }

    fn line_of(&self, row: usize) -> usize {
        let above = self.headings.iter().enumerate();
        row + above.filter(|(before, own)| *own - before <= row).count()
    }

    fn at(&self, line: usize) -> Line {
        let before = self.headings_before(line);
        if self.headings.contains(&line) {
            Line::Heading(before)
        } else {
            Line::Row(line - before)
        }
    }

    fn top(&self, line: usize) -> Pixels {
        let headings = self.headings_before(line);
        ROW * (line - headings) as f32 + HEADING * headings as f32
    }

    fn height(&self) -> Pixels {
        self.top(self.count())
    }

    /// The lines with a part between these two.
    fn between(&self, top: Pixels, bottom: Pixels) -> Range<usize> {
        let begin = (0..self.count()).take_while(|line| self.top(line + 1) <= top);
        let begin = begin.count();
        let shown = (begin..self.count()).take_while(|line| self.top(*line) < bottom);
        begin..begin + shown.count()
    }

    /// The line at the top when the list opens, so that `row` is to see. It is in the middle if it is
    /// not on the first page.
    fn opens_at(&self, row: usize, height: Pixels) -> usize {
        let fit = (height / ROW).floor().max(1.) as usize;
        let line = self.line_of(row);
        // The first row has its heading above it.
        if row == 0 || line < fit {
            return 0;
        }
        let last = self.count().saturating_sub(fit);
        line.saturating_sub(fit / 2).min(last)
    }

    /// How far to scroll from `now` so that all of a row is to see.
    fn reveal(&self, row: usize, now: Pixels, height: Pixels) -> Pixels {
        if row == 0 {
            return px(0.);
        }
        let top = self.top(self.line_of(row));
        now.max(top + ROW - height).min(top)
    }
}

/// How far a list is scrolled.
#[derive(Debug, Clone, Default)]
pub(super) struct Rows(ScrollHandle);

impl Rows {
    /// A list that opens with a row in view. `height` is what there is to see of it.
    pub(super) fn open(pane: &Pane, row: Option<usize>, height: Pixels) -> Self {
        let rows = Self::default();
        if let Some(row) = row {
            let places = Places::of(pane);
            rows.go_to(places.top(places.opens_at(row, height)));
        }
        rows
    }

    pub(super) fn handle(&self) -> ScrollHandle {
        self.0.clone()
    }

    /// Brings a row into view that the keys went to.
    pub(super) fn follow(&self, pane: &Pane, row: usize) {
        let height = self.0.bounds().size.height;
        self.go_to(Places::of(pane).reveal(row, -self.0.offset().y, height));
    }

    fn go_to(&self, top: Pixels) {
        self.0.set_offset(point(px(0.), -top));
    }

    /// `end` is what comes after the rows, and scrolls with them.
    pub(super) fn draw(
        &self,
        name: Name,
        pane: &Pane,
        mut row: impl FnMut(usize) -> AnyElement,
        mut heading: impl FnMut(&Heading) -> AnyElement,
        end: Div,
        window: &Window,
    ) -> Stateful<Div> {
        let places = Places::of(pane);
        let headings = pane.headings();
        // It can have fewer rows than when it was scrolled.
        let seen = self.0.bounds().size.height;
        let last = (places.height() - seen).max(px(0.));
        let top = (-self.0.offset().y).min(last);
        // Its own height is not known before it was drawn, but it fits into the window.
        let bottom = top + window.viewport_size().height;
        let lines = places.between(top, bottom).map(|line| {
            let content = match places.at(line) {
                Line::Row(at) => row(at),
                Line::Heading(at) => heading(&headings[at].1),
            };
            let place = div().absolute().left_0().right_0();
            place.top(places.top(line)).child(content)
        });
        let lines = div()
            .relative()
            .flex_none()
            .w_full()
            .h(places.height())
            .children(lines);
        div()
            .named(name)
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.0)
            .child(lines)
            .child(end.flex_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two rows below the first heading, and eight below the second.
    fn places() -> Places {
        Places {
            rows: 10,
            headings: vec![0, 3],
        }
    }

    #[test]
    fn rows_are_below_their_headings() {
        let places = places();
        let lines = [
            Line::Heading(0),
            Line::Row(0),
            Line::Row(1),
            Line::Heading(1),
            Line::Row(2),
        ];
        assert_eq!([0, 1, 2, 3, 4].map(|line| places.at(line)), lines);
        assert_eq!([0, 1, 2, 9].map(|row| places.line_of(row)), [1, 2, 4, 11]);
        assert_eq!(places.top(4), HEADING * 2. + ROW * 2.);
        assert_eq!(places.height(), HEADING * 2. + ROW * 10.);
    }

    #[test]
    fn only_lines_in_view_are_drawn() {
        let places = places();
        assert_eq!(places.between(px(0.), HEADING), 0..1);
        assert_eq!(places.between(px(1.), HEADING + px(1.)), 0..2);
        assert_eq!(places.between(HEADING, HEADING + ROW), 1..2);
        assert_eq!(places.between(places.top(10), px(9999.)), 10..12);
    }

    #[test]
    fn it_opens_with_the_row_in_the_middle() {
        let places = places();
        let height = ROW * 4.5;
        assert_eq!(places.opens_at(0, height), 0);
        assert_eq!(places.opens_at(1, height), 0);
        assert_eq!(places.opens_at(4, height), 4);
        assert_eq!(places.opens_at(9, height), 8);
    }

    #[test]
    fn it_scrolls_no_further_than_it_has_to() {
        let places = places();
        let height = ROW * 4.;
        let row = places.top(places.line_of(6));
        assert_eq!(places.reveal(6, px(0.), height), row + ROW - height);
        assert_eq!(places.reveal(6, row + px(9.), height), row);
        assert_eq!(places.reveal(6, row - px(9.), height), row - px(9.));
        // The heading of the first row comes with it.
        assert_eq!(places.reveal(0, row, height), px(0.));
    }
}
