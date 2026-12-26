//! Where everything is on the page of a file. Only what is close to the place that the page is scrolled to is measured,
//! and the rest is guessed.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use super::buffer::{Lines, Step};
use super::text::Text;
use super::wrapping::{Spaces, wrapped};
use crate::diff::document::guessed_letters;
use crate::diff::fragments::Shown;
use crate::diff::{Fragment, Ruler, Stretch, word_at};

/// Lines that are not wrapped are measured in strips of so many bytes.
const STRIP: usize = 4096;
/// More lines than these are forgotten when they are out of sight.
const REMEMBERED: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    pub line_height: f64,
    /// Above the first line and below the last one.
    pub around: f64,
    pub wrap: Option<Wrap>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wrap {
    /// How wide a row may be.
    pub room: f64,
    pub spaces: Spaces,
}

/// A row of a line, or a strip of a long one.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// Its places are those in the line.
    pub fragment: Fragment,
    pub x: f64,
    /// From the top of the line.
    pub y: f64,
}

/// Where a caret can be.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spot {
    pub place: usize,
    /// It is at the end of a row, and not at the start of the next one, where the line goes on.
    pub ends_row: bool,
}

impl Spot {
    pub const fn at(place: usize) -> Self {
        Self {
            place,
            ends_row: false,
        }
    }
}

/// What is at a place of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// The place between letters that is closest.
    pub spot: Spot,
    /// Where the letter starts that is there.
    pub letter: usize,
}

/// A part of a row that is selected.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub y: f64,
    pub from: f64,
    /// The end of the page if there is none.
    pub to: Option<f64>,
}

/// What stays in its place when lines above it get another height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    place: usize,
    /// How far the page is scrolled beyond the top of its row.
    beyond: f64,
}

#[derive(Debug, Clone)]
struct Measured {
    placed: Vec<Placed>,
    /// Which strips of the line these are.
    strips: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct Document {
    text: Arc<Text>,
    setting: Setting,
    /// How wide most letters are.
    letter: f64,
    /// The rows of each line, if lines are wrapped, and whether they are only guessed.
    rows: Vec<(u32, bool)>,
    /// Where each line starts, in rows.
    tops: Vec<u64>,
    measured: HashMap<usize, Measured>,
    /// Where the strips of long lines start.
    strips: HashMap<usize, Arc<[f64]>>,
    width: f64,
}

impl Document {
    pub fn new(text: Arc<Text>, setting: Setting, ruler: &impl Ruler) -> Self {
        let letter = ruler.width("M");
        let letters = (0..text.line_count()).map(|at| guessed_letters(text.line(at)));
        let (mut rows, mut width) = (Vec::new(), 0.);
        if let Some(wrap) = setting.wrap {
            let in_row = letters_in(&wrap, letter);
            rows = letters.map(|count| guessed_rows(count, in_row)).collect();
        } else {
            width = letters.max().unwrap_or(0) as f64 * letter;
        }
        let mut document = Self {
            text,
            setting,
            letter,
            rows,
            tops: Vec::new(),
            measured: HashMap::new(),
            strips: HashMap::new(),
            width,
        };
        document.stack();
        document
    }

    pub fn text(&self) -> &Arc<Text> {
        &self.text
    }

    /// Goes on with the text after a change. Only the lines that changed are guessed anew.
    pub fn follow(&mut self, step: &Step) {
        let Lines {
            first,
            before,
            after,
        } = step.lines();
        self.text = step.after.clone();
        let removed = (first..before).map(|line| guessed_letters(step.before.line(line)));
        let added = (first..after).map(|line| guessed_letters(step.after.line(line)));
        if let Some(wrap) = self.setting.wrap {
            let in_row = letters_in(&wrap, self.letter);
            let rows = added.map(|count| guessed_rows(count, in_row));
            self.rows.splice(first..before, rows);
            self.stack();
        } else {
            let width = |letters: Option<usize>| letters.unwrap_or(0) as f64 * self.letter;
            if width(removed.max()) >= self.width {
                let all = (0..self.text.line_count()).map(|at| guessed_letters(self.text.line(at)));
                self.width = width(all.max());
            } else {
                self.width = self.width.max(width(added.max()));
            }
        }
        let line = |line: usize| match line {
            _ if line < first => Some(line),
            _ if line < before => None,
            _ => Some(line - before + after),
        };
        let measured = std::mem::take(&mut self.measured).into_iter();
        self.measured = measured
            .filter_map(|(at, own)| Some((line(at)?, own)))
            .collect();
        let strips = std::mem::take(&mut self.strips).into_iter();
        self.strips = strips
            .filter_map(|(at, own)| Some((line(at)?, own)))
            .collect();
    }

    pub fn setting(&self) -> &Setting {
        &self.setting
    }

    /// The widest line.
    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.top(self.text.line_count()) + self.setting.around
    }

    fn stack(&mut self) {
        let mut top = 0;
        self.tops.clear();
        self.tops.extend(self.rows.iter().map(|(rows, _)| {
            top += u64::from(*rows);
            top - u64::from(*rows)
        }));
        self.tops.push(top);
    }

    /// Where a line starts, or the last one ends.
    pub fn top(&self, line: usize) -> f64 {
        let row = if self.setting.wrap.is_some() {
            self.tops[line]
        } else {
            line as u64
        };
        self.setting.around + row as f64 * self.setting.line_height
    }

    /// The lines that a stretch of the page meets.
    pub fn lines_in(&self, stretch: Stretch) -> Range<usize> {
        let row = |y: f64| (y - self.setting.around) / self.setting.line_height;
        let (first, end) = (row(stretch.top), row(stretch.top + stretch.height));
        let (first, end) = (first.floor().max(0.) as u64, end.ceil().max(0.) as u64);
        let count = self.text.line_count();
        if self.setting.wrap.is_none() {
            return (first as usize).min(count)..(end as usize).min(count);
        }
        let start = self.tops.partition_point(|top| *top <= first).max(1) - 1;
        let end = self.tops.partition_point(|top| *top < end);
        start.min(count)..end.min(count)
    }

    /// The parts of a line that were measured.
    pub fn placed(&self, line: usize) -> &[Placed] {
        self.measured.get(&line).map_or(&[], |line| &line.placed)
    }

    /// Measures what is in sight, and moves the page if that moves its first line. `sideways` is what is seen of lines
    /// that are not wrapped.
    pub fn settle(
        &mut self,
        scroll: &mut f64,
        view: f64,
        sideways: Range<f64>,
        ruler: &impl Ruler,
    ) {
        let mut anchor = self.anchor(*scroll);
        loop {
            // Some more on both sides, so that little is measured while it is scrolled.
            let near = self.lines_in(Stretch {
                top: *scroll - view / 2.,
                height: view * 2.,
            });
            let mut has_moved = false;
            for line in near.clone() {
                has_moved |= self.measure(line, &sideways, ruler);
            }
            if self.measured.len() > REMEMBERED + near.len() {
                self.measured.retain(|line, _| near.contains(line));
            }
            if !has_moved {
                return;
            }
            self.stack();
            // Its row is known better now.
            *scroll = self.scroll_to(&anchor);
            anchor = self.anchor(*scroll);
        }
    }

    /// Measures the line of a place, so that its position is exact.
    pub fn measure_at(&mut self, place: usize, ruler: &impl Ruler) {
        let text = self.text.clone();
        let line = text.line_at(place);
        let at = place - text.range(line).start;
        let mut sideways = 0. ..0.;
        if self.setting.wrap.is_none() {
            let starts = self.strip_starts(line, text.line(line));
            let x = starts[(at / STRIP).min(starts.len() - 1)];
            // The place can be at the very start of what is after it.
            sideways = x..x + self.letter * 8.;
            if at % STRIP < 4 && at >= STRIP {
                sideways.start -= self.letter;
            }
        }
        if self.measure(line, &sideways, ruler) {
            self.stack();
        }
    }

    /// The spot at a place of the page that may be out of sight. Everything between it and `from` is measured.
    pub fn reach(&mut self, x: f64, y: f64, from: f64, ruler: &impl Ruler) -> Spot {
        let sideways = x..x + self.letter;
        loop {
            let between = Stretch {
                top: y.min(from),
                height: (y - from).abs(),
            };
            let mut has_moved = false;
            let lines = self.lines_in(between);
            let last = self.text.line_count() - 1;
            for line in lines.start.min(last)..=lines.end.min(last) {
                has_moved |= self.measure(line, &sideways, ruler);
            }
            if !has_moved {
                return self.hit(x, y).spot;
            }
            self.stack();
        }
    }

    /// Tells whether the line has another height now.
    fn measure(&mut self, line: usize, sideways: &Range<f64>, ruler: &impl Ruler) -> bool {
        let text = self.text.clone();
        let content = text.line(line);
        let Some(wrap) = self.setting.wrap else {
            self.measure_strips(line, content, sideways, ruler);
            return false;
        };
        if self.measured.contains_key(&line) {
            return false;
        }
        let rows = wrapped(content, wrap.room, wrap.spaces, ruler);
        let placed = rows.into_iter().enumerate().map(|(at, fragment)| Placed {
            fragment,
            x: 0.,
            y: at as f64 * self.setting.line_height,
        });
        let placed: Vec<_> = placed.collect();
        let before = std::mem::replace(&mut self.rows[line], (placed.len() as u32, false));
        let has_moved = before.0 != self.rows[line].0;
        self.measured.insert(
            line,
            Measured {
                placed,
                strips: 0..1,
            },
        );
        has_moved
    }

    fn measure_strips(
        &mut self,
        line: usize,
        content: &str,
        sideways: &Range<f64>,
        ruler: &impl Ruler,
    ) {
        let starts = self.strip_starts(line, content);
        let first = starts.partition_point(|x| *x <= sideways.start).max(1) - 1;
        let end = starts.partition_point(|x| *x < sideways.end).max(first + 1);
        let strips = first..end;
        let is_known = |known: &Measured| known.strips == strips;
        if self.measured.get(&line).is_some_and(is_known) {
            return;
        }
        let placed = strips.clone().map(|strip| {
            let part = strip_start(content, strip)..strip_start(content, strip + 1);
            let shown = Shown::new(&content[part.clone()]);
            let mut fragment = shown.fragment(0..shown.letters.len(), ruler);
            fragment.range = part.clone();
            for letter in &mut fragment.letters {
                letter.start += part.start;
            }
            Placed {
                fragment,
                x: starts[strip],
                y: 0.,
            }
        });
        let placed: Vec<_> = placed.collect();
        let end = placed
            .last()
            .map_or(0., |last| last.x + last.fragment.width);
        self.width = self.width.max(end);
        self.measured.insert(line, Measured { placed, strips });
    }

    fn strip_starts(&mut self, line: usize, content: &str) -> Arc<[f64]> {
        if content.len() <= STRIP {
            return Arc::new([0.]);
        }
        let letter = self.letter;
        let starts = self.strips.entry(line).or_insert_with(|| {
            let mut x = 0.;
            let strips = 0..content.len().div_ceil(STRIP);
            let starts = strips.map(|strip| {
                let part = strip_start(content, strip)..strip_start(content, strip + 1);
                let start = x;
                x += guessed_letters(&content[part]) as f64 * letter;
                start
            });
            starts.collect()
        });
        starts.clone()
    }

    /// The row of a line that a place in the line is in.
    fn row_of(&self, line: usize, at: usize, ends_row: bool) -> Option<&Placed> {
        let placed = self.placed(line);
        let after = placed.partition_point(|part| {
            let start = part.fragment.range.start;
            start < at || start == at && !ends_row
        });
        placed.get(after.max(1) - 1)
    }

    /// The part of the text that is in the same row.
    pub fn row(&self, spot: Spot) -> Range<usize> {
        let line = self.text.line_at(spot.place);
        let range = self.text.range(line);
        let row = self.row_of(line, spot.place - range.start, spot.ends_row);
        match row.filter(|_| self.setting.wrap.is_some()) {
            Some(row) => {
                let row = &row.fragment.range;
                range.start + row.start..range.start + row.end
            }
            None => range,
        }
    }

    /// How far a place is from the start of its line, and from the top of the page.
    pub fn position(&self, spot: Spot) -> (f64, f64) {
        let Spot { place, ends_row } = spot;
        let line = self.text.line_at(place);
        let range = self.text.range(line);
        let at = place.min(range.end) - range.start;
        let top = self.top(line);
        match self.row_of(line, at, ends_row) {
            Some(row) if row.fragment.range.start <= at && at <= row.fragment.range.end => {
                let before = row.fragment.width_of(row.fragment.range.start..at);
                (row.x + before, top + row.y)
            }
            _ if self.setting.wrap.is_some() => (0., top),
            _ => {
                let letters = guessed_letters(&self.text.line(line)[..at]);
                (letters as f64 * self.letter, top)
            }
        }
    }

    /// Holds the row that is at the top.
    pub fn anchor(&self, scroll: f64) -> Anchor {
        let first = self.lines_in(Stretch {
            top: scroll,
            height: self.setting.line_height,
        });
        let line = first.start.min(self.text.line_count() - 1);
        let inner = scroll - self.top(line);
        let rows = self.placed(line).iter();
        let row = rows.take_while(|row| row.y <= inner).last();
        let start = row.map_or(0, |row| row.fragment.range.start);
        Anchor {
            place: self.text.range(line).start + start,
            beyond: inner - row.map_or(0., |row| row.y),
        }
    }

    /// Where the page has to be scrolled to for that. The anchor may be of another page of the same text.
    pub fn scroll_to(&self, anchor: &Anchor) -> f64 {
        self.position(Spot::at(anchor.place)).1 + anchor.beyond
    }

    pub fn hit(&self, x: f64, y: f64) -> Hit {
        let line = self.lines_in(Stretch { top: y, height: 0. });
        let last = self.text.line_count() - 1;
        let line = if y < self.setting.around {
            0
        } else {
            line.start.min(last)
        };
        let start = self.text.range(line).start;
        let inner = y - self.top(line);
        let is_before = |part: &&Placed| part.y <= inner && part.x <= x;
        let placed = self.placed(line);
        let Some(part) = placed.iter().rev().find(is_before).or(placed.first()) else {
            return Hit {
                spot: Spot::at(start),
                letter: start,
            };
        };
        let (place, letter) = part.fragment.closest(x - part.x);
        let goes_on = placed.last().is_some_and(|last| last.y > part.y);
        Hit {
            spot: Spot {
                place: start + place,
                ends_row: goes_on && place == part.fragment.range.end,
            },
            letter: start + letter,
        }
    }

    /// The word, or the spaces or signs, at a letter.
    pub fn word(&self, letter: usize) -> Range<usize> {
        let line = self.text.line_at(letter);
        let start = self.text.range(line).start;
        let word = word_at(self.text.line(line), letter - start);
        start + word.start..start + word.end
    }

    /// The line at a place, with its break.
    pub fn line(&self, place: usize) -> Range<usize> {
        let line = self.text.line_at(place);
        self.text.range(line).start..self.text.next_start(line)
    }

    /// What is selected of the rows of some lines.
    pub fn marks(&self, selected: &Range<usize>, lines: Range<usize>) -> Vec<Mark> {
        let mut marks = Vec::new();
        for line in lines {
            let range = self.text.range(line);
            let next = self.text.next_start(line);
            if selected.end <= range.start || selected.start > range.end {
                continue;
            }
            for part in self.placed(line) {
                let fragment = &part.fragment;
                let from = range.start + fragment.range.start;
                let to = range.start + fragment.range.end;
                let is_last = to == range.end;
                if selected.end <= from && from < to || selected.start >= to && !is_last {
                    continue;
                }
                let x = |place: usize| {
                    part.x + fragment.width_of(fragment.range.start..place - range.start)
                };
                let goes_on = selected.end > to || is_last && selected.end == next && next > to;
                let mark = Mark {
                    y: self.top(line) + part.y,
                    from: x(selected.start.max(from)),
                    to: (!goes_on).then(|| x(selected.end.max(from))),
                };
                // Strips of one row are one mark.
                match marks.last_mut() {
                    Some(Mark { y, to, .. }) if *y == mark.y => *to = mark.to,
                    _ => marks.push(mark),
                }
            }
        }
        marks
    }
}

fn letters_in(wrap: &Wrap, letter: f64) -> usize {
    (wrap.room / letter).floor().max(1.) as usize
}

fn guessed_rows(letters: usize, in_row: usize) -> (u32, bool) {
    (letters.div_ceil(in_row).max(1) as u32, true)
}

/// Where a strip of a line starts, or the line ends.
fn strip_start(line: &str, strip: usize) -> usize {
    line.floor_char_boundary(strip * STRIP)
}

#[cfg(test)]
mod tests {
    use super::super::buffer::{Buffer, Change, Edit, Kind, Selection};
    use super::*;

    struct Even;

    impl Ruler for Even {
        fn width(&self, text: &str) -> f64 {
            text.chars().count() as f64 * 10.
        }
    }

    fn document(text: &str, room: Option<f64>) -> Document {
        let setting = Setting {
            line_height: 20.,
            around: 16.,
            wrap: room.map(|room| Wrap {
                room,
                spaces: Spaces::Stay,
            }),
        };
        Document::new(Arc::new(Text::new(text.into())), setting, &Even)
    }

    fn settled(text: &str, room: Option<f64>) -> Document {
        let mut document = document(text, room);
        document.settle(&mut 0., 1000., 0. ..500., &Even);
        document
    }

    #[test]
    fn lines_are_below_each_other() {
        let page = settled("one\ntwo\n\nfour", None);
        assert_eq!(page.height(), 112.);
        assert_eq!(page.width(), 40.);
        assert_eq!(page.position(Spot::at(9)), (0., 76.));
        assert_eq!(page.position(Spot::at(11)), (20., 76.));
        assert_eq!(
            page.hit(16., 40.),
            Hit {
                spot: Spot::at(6),
                letter: 5
            }
        );
        assert_eq!(page.hit(900., 0.).spot.place, 3);
        assert_eq!(page.hit(900., 900.).spot.place, 13);
        assert_eq!(page.word(5), 4..7);
        assert_eq!(page.line(5), 4..8);
    }

    #[test]
    fn the_first_line_in_sight_stays_when_others_are_measured() {
        // Each line is guessed to need two rows, and needs three.
        let text = "aaaaaaa aaaa aaaaaaa\n".repeat(300);
        let mut page = document(&text, Some(100.));
        assert_eq!(page.top(100), 16. + 100. * 2. * 20.);
        let mut scroll = page.top(100) + 5.;
        page.settle(&mut scroll, 200., 0. ..100., &Even);
        assert_eq!(scroll, page.top(100) + 5.);
        assert_eq!(page.top(101) - page.top(100), 60.);
        assert_eq!(page.top(1), 16. + 40.);
        let seen = page.lines_in(Stretch {
            top: scroll,
            height: 200.,
        });
        assert_eq!(seen, 100..104);
        assert!(seen.into_iter().all(|line| page.placed(line).len() == 3));
    }

    #[test]
    fn of_a_long_line_only_what_is_in_sight_is_measured() {
        let mut page = document(&"0123456789".repeat(100_000), None);
        assert_eq!(page.width(), 1e7);
        page.settle(&mut 0., 100., 5e6..5.001e6, &Even);
        let letters: usize = page
            .placed(0)
            .iter()
            .map(|part| part.fragment.letters.len())
            .sum();
        assert_eq!(letters, STRIP);
        assert_eq!(page.hit(5e6 + 34., 20.).spot.place, 500_003);
        assert_eq!(page.position(Spot::at(500_003)).0, 5e6 + 30.);
        assert_eq!(page.position(Spot::at(3)).0, 30.);
    }

    #[test]
    fn a_selection_goes_on_to_the_end_of_the_page() {
        let mark = |y, from, to| Mark { y, from, to };
        let page = settled("one\ntwo\n\nfour", None);
        assert_eq!(page.marks(&(1..2), 0..4), [mark(16., 10., Some(20.))]);
        assert_eq!(
            page.marks(&(1..11), 0..4),
            [
                mark(16., 10., None),
                mark(36., 0., None),
                mark(56., 0., None),
                mark(76., 0., Some(20.)),
            ]
        );
        // The whole second line.
        assert_eq!(page.marks(&(4..8), 0..4), [mark(36., 0., None)]);
        let wrapped = settled("aaaa bbbb", Some(50.));
        assert_eq!(
            wrapped.marks(&(2..7), 0..1),
            [mark(16., 20., None), mark(36., 0., Some(20.))]
        );
    }

    #[test]
    fn a_change_leaves_what_was_measured() {
        for room in [None, Some(60.)] {
            let text = Arc::new(Text::new("one\ntwo three\nfour\nfive six\n".into()));
            let mut page = settled(text.whole(), room);
            let mut buffer = Buffer::new(text);
            for change in [
                Change::new(5..9, "x\ny\nzzzz zzz"),
                Change::new(0..3, ""),
                Change::new(1..10, ""),
            ] {
                let edit = Edit {
                    changes: vec![change],
                    selection: Selection::default(),
                    kind: Kind::Other,
                };
                buffer.edit(edit, std::time::Duration::ZERO);
                for step in buffer.take_steps() {
                    page.follow(&step);
                }
                page.settle(&mut 0., 1000., 0. ..500., &Even);
                let fresh = settled(buffer.text().whole(), room);
                assert_eq!(
                    (page.height(), page.width()),
                    (fresh.height(), fresh.width())
                );
                for line in 0..buffer.text().line_count() {
                    assert_eq!(page.placed(line), fresh.placed(line));
                    assert_eq!(page.top(line), fresh.top(line));
                }
            }
        }
    }

    #[test]
    fn a_caret_can_end_a_row() {
        let mut page = document("aaaa bbbb\ncc", Some(50.));
        page.measure_at(0, &Even);
        let end = Spot {
            place: 5,
            ends_row: true,
        };
        assert_eq!(page.position(end), (50., 16.));
        assert_eq!(page.position(Spot::at(5)), (0., 36.));
        assert_eq!((page.row(end), page.row(Spot::at(5))), (0..5, 5..9));
        assert_eq!(page.reach(900., 20., 20., &Even), end);
        assert_eq!(page.reach(10., 60., 20., &Even), Spot::at(11));
    }

    #[test]
    fn a_caret_far_out_in_a_long_line_is_found() {
        let mut page = document(&"0123456789".repeat(10_000), None);
        for place in [0, STRIP, STRIP + 1, 50_000, 100_000] {
            page.measure_at(place, &Even);
            assert_eq!(page.position(Spot::at(place)).0, place as f64 * 10.);
            assert_eq!(
                page.reach(place as f64 * 10., 20., 20., &Even),
                Spot::at(place)
            );
        }
    }
}
