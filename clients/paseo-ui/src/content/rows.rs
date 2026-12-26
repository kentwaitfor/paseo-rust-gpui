//! The lines of code, output or a change, one below the other, and where they are.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{Hsla, Pixels};
use paseo_content::changes::{self, Kind};
use paseo_content::markdown::copy::Spot;
use paseo_highlight::{Language, Styles};

use super::code::{self, MAX_COLORED};
use super::face::{Face, FaceKind, Fonts, Reach};
use super::page::{Area, Corners, Page, Placed, SetText, Shape};
use super::passage::{Builder, Frame, Line, Look, Passage, Setting, Side, Spaces};
use super::style::Style;
use crate::color::Color;

const LINE: f32 = 18.;
/// Above and below each line of a change.
const BESIDE_CHANGED: f32 = 4.;

const ADDED: Color = Color::hex(0x2ea043);
const REMOVED: Color = Color::hex(0xf85149);

/// What a piece of text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Muted,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
enum Ink {
    Tone(Tone),
    Code(Option<Styles>),
}

/// How the lines belong together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// They are one text.
    Text,
    /// Each stands for itself. Empty ones are not copied then, and without a number they have no height.
    Lines,
    Change,
}

#[derive(Debug, Clone, PartialEq)]
struct Row {
    text: String,
    /// How long each piece is.
    pieces: Vec<(usize, Ink)>,
    changed: Vec<Range<usize>>,
    /// What it is in a change.
    kind: Kind,
}

impl Row {
    fn new(text: String, pieces: Vec<(usize, Ink)>) -> Self {
        Self {
            text,
            pieces,
            changed: Vec::new(),
            kind: Kind::Context,
        }
    }
}

/// Lines to show in a [`Listing`].
///
/// [`Listing`]: super::Listing
#[derive(Debug, Clone, PartialEq)]
pub struct Rows {
    form: Form,
    /// The number of the first line, if they have numbers.
    first: Option<i64>,
    rows: Vec<Row>,
    /// Where each part of a text starts.
    parts: Vec<Spot>,
}

impl Rows {
    /// Text that somebody wrote or a program printed. A selection stays in a part as long as the part says the same, so
    /// what grows is to be a part of its own.
    pub fn text(pieces: &[(&str, Tone)]) -> Self {
        let mut rows = vec![Row::new(String::new(), Vec::new())];
        let mut parts = Vec::with_capacity(pieces.len());
        for (text, tone) in pieces {
            parts.push(Spot {
                leaf: rows.len() - 1,
                at: rows.last().map_or(0, |row| row.text.len()),
            });
            for (at, line) in text.replace("\r\n", "\n").split('\n').enumerate() {
                if at > 0 {
                    rows.push(Row::new(String::new(), Vec::new()));
                }
                let row = rows.last_mut().expect("there is always one");
                row.text.push_str(line);
                row.pieces.push((line.len(), Ink::Tone(*tone)));
            }
        }
        // A line break at the end does not start a line.
        if rows.last().is_some_and(|row| row.text.is_empty()) {
            rows.pop();
        }
        Self {
            form: Form::Text,
            first: None,
            rows,
            parts,
        }
    }

    /// A file, with the number of its first line if the lines are to have numbers.
    pub fn file(text: &str, path: &str, first_line: Option<i64>) -> Self {
        // The original shows a file as one text then, without numbers.
        if path.is_empty() || text.is_empty() || text.encode_utf16().count() > MAX_COLORED {
            return Self::text(&[(text, Tone::Plain)]);
        }
        let colored = code::pieces(text, path).into_iter();
        let rows = text.split('\n').zip(colored).map(|(line, pieces)| {
            let pieces = pieces.into_iter();
            let pieces = pieces.map(|(length, styles)| (length, Ink::Code(styles)));
            Row::new(line.to_owned(), pieces.collect())
        });
        Self {
            form: Form::Lines,
            first: first_line,
            rows: rows.collect(),
            parts: Vec::new(),
        }
    }

    /// What changed in a file.
    pub fn change(lines: &[changes::Line], path: &str) -> Self {
        let [mut before, mut after] = [Kind::Removed, Kind::Added]
            .map(|side| colored_side(lines, path, side).map(Vec::into_iter));
        let next = |lines: &mut Option<std::vec::IntoIter<code::Pieces>>| lines.as_mut()?.next();
        let rows = lines.iter().map(|line| {
            let kind = line.kind;
            let tone = match kind {
                Kind::Added | Kind::Removed => Ink::Tone(Tone::Plain),
                Kind::Context | Kind::Header => Ink::Tone(Tone::Muted),
            };
            // A line that did not change is in both files, and has the colors of the later one.
            let colors = match kind {
                Kind::Header => None,
                Kind::Removed => next(&mut before),
                Kind::Added => next(&mut after),
                Kind::Context => {
                    next(&mut before);
                    next(&mut after)
                }
            };
            let Some(colors) = colors else {
                let pieces = vec![(line.text.len(), tone)];
                return Row {
                    kind,
                    changed: line.changed.clone(),
                    ..Row::new(line.text.clone(), pieces)
                };
            };
            let sign = kind.sign();
            let code = colors.into_iter();
            let code = code.map(|(length, styles)| (length, Ink::Code(styles)));
            Row {
                kind,
                changed: line.changed.clone(),
                ..Row::new(
                    format!("{sign}{}", line.code()),
                    [(sign.len(), tone)].into_iter().chain(code).collect(),
                )
            }
        });
        Self {
            form: Form::Change,
            first: None,
            rows: rows.collect(),
            parts: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    fn has_height(&self, row: &Row) -> bool {
        self.form != Form::Lines || self.first.is_some() || !row.text.is_empty()
    }

    /// Where a line ends for somebody who selects all of it.
    pub(crate) fn line_end(&self, row: usize) -> Spot {
        if self.first.is_some() && row + 1 < self.rows.len() {
            return Spot {
                leaf: row + 1,
                at: 0,
            };
        }
        let is_last = row + 1 == self.rows.len();
        let break_after = usize::from(self.form != Form::Text && !is_last);
        Spot {
            leaf: row,
            at: self.rows[row].text.len() + break_after,
        }
    }

    /// What a selection looks like. The line break after a line that is selected as a whole is not shown.
    pub(crate) fn shown(&self, selected: Range<Spot>) -> Range<Spot> {
        let mut end = selected.end;
        if let Some(row) = self.rows.get(end.leaf) {
            end.at = end.at.min(row.text.len());
        }
        selected.start..end
    }

    pub(crate) fn copied(&self, selected: Range<Spot>) -> String {
        let Range { start, end } = selected;
        let mut copied: Option<String> = None;
        let mut is_after_empty = false;
        let rows = self.rows.iter().enumerate();
        for (at, row) in rows.skip(start.leaf).take_while(|(at, _)| *at <= end.leaf) {
            let from = if at == start.leaf { start.at } else { 0 };
            let to = if at == end.leaf {
                end.at
            } else {
                row.text.len()
            };
            if self.form != Form::Text && row.text.is_empty() {
                is_after_empty |= self.has_height(row);
                continue;
            }
            is_after_empty = to > row.text.len();
            let part = row.text.get(from..to.min(row.text.len())).unwrap_or("");
            match &mut copied {
                Some(copied) => {
                    copied.push('\n');
                    copied.push_str(part);
                }
                None => copied = Some(part.to_owned()),
            }
        }
        let mut copied = copied.unwrap_or_default();
        if is_after_empty && !copied.is_empty() {
            copied.push('\n');
        }
        copied
    }

    /// Where the edge of a selection is when `later` is shown instead. As in a browser, it goes to the start of its part
    /// or line if that says something else then.
    pub(crate) fn edge_in(&self, later: &Self, edge: Spot) -> Spot {
        let Some(part) = self.parts.iter().rposition(|start| *start <= edge) else {
            let is_same = self.line(edge.leaf) == later.line(edge.leaf);
            return Spot {
                at: if is_same { edge.at } else { 0 },
                ..edge
            };
        };
        let before = self.parts[part];
        let Some(&after) = later.parts.get(part) else {
            return Spot::default();
        };
        if !self.part(part).eq(later.part(part)) {
            return after;
        }
        let is_first_line = edge.leaf == before.leaf;
        Spot {
            leaf: edge.leaf - before.leaf + after.leaf,
            at: if is_first_line {
                edge.at - before.at + after.at
            } else {
                edge.at
            },
        }
    }

    fn line(&self, row: usize) -> Option<&str> {
        self.rows.get(row).map(|row| row.text.as_str())
    }

    /// The lines of a part of a text.
    fn part(&self, part: usize) -> impl Iterator<Item = &str> {
        let start = self.parts[part];
        let end = self.parts.get(part + 1).copied();
        let last = end.map_or(usize::MAX, |end| end.leaf);
        let rows = self.rows.iter().enumerate();
        let rows = rows.skip(start.leaf).take_while(move |(at, _)| *at <= last);
        rows.map(move |(at, row)| {
            let from = if at == start.leaf { start.at } else { 0 };
            let to = end.filter(|end| end.leaf == at);
            &row.text[from..to.map_or(row.text.len(), |end| end.at)]
        })
    }
}

/// The colors of a file before or after a change, as far as the change shows it, if they are known.
fn colored_side(lines: &[changes::Line], path: &str, side: Kind) -> Option<Vec<code::Pieces>> {
    Language::of_file(path)?;
    let lines = lines.iter();
    let lines = lines.filter(|line| line.kind == side || line.kind == Kind::Context);
    let lines: Vec<_> = lines.map(changes::Line::code).collect();
    let file = lines.join("\n");
    if lines.is_empty() || file.encode_utf16().count() > MAX_COLORED {
        return None;
    }
    Some(code::pieces(&file, path))
}

/// How a text looks that goes on in the next line where the room ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wrapped {
    /// Of the font of the interface. Without it, the text is in the font of code.
    pub size: Option<Pixels>,
    pub line_height: Pixels,
    pub color: Color,
}

/// A line as it is drawn. It can take several if it wraps.
#[derive(Clone)]
struct Drawn {
    passage: Rc<Passage>,
    lines: Rc<[Line]>,
}

/// Where the lines are for a certain look.
pub(crate) struct Layout {
    rows: Rc<Rows>,
    style: Style,
    scale: f32,
    /// With how wide it can be.
    wrapped: Option<(Wrapped, f32)>,
    /// Where each line starts, and where the last one ends.
    tops: Vec<f32>,
    pub width: f32,
    /// How wide the numbers are, with the space after them.
    beside: f32,
    digits: usize,
    space: f32,
    drawn: RefCell<HashMap<usize, Drawn>>,
}

fn face(style: &Style, wrapped: Option<Wrapped>) -> Face {
    let face = style.code_face();
    match wrapped.and_then(|wrapped| wrapped.size) {
        Some(size) => Face {
            kind: FaceKind::Text,
            size: size.into(),
            ..face
        },
        None => face,
    }
}

impl Layout {
    pub fn new(
        rows: Rc<Rows>,
        style: &Style,
        wrapped: Option<(Wrapped, f32)>,
        fonts: &Fonts,
    ) -> Self {
        let digits = rows.first.map_or(0, |first| {
            let last = first + rows.rows.len() as i64 - 1;
            last.to_string().len().max(2)
        });
        let face = face(style, wrapped.map(|(wrapped, _)| wrapped));
        let width_of = |text: &str| f32::from(fonts.shape(text, face).width);
        let beside = rows.first.map_or(0., |_| width_of(&" ".repeat(digits + 1)));
        let mut layout = Self {
            style: style.clone(),
            scale: fonts.scale,
            wrapped,
            tops: Vec::with_capacity(rows.rows.len() + 1),
            width: 0.,
            beside,
            digits,
            space: width_of(" "),
            drawn: RefCell::default(),
            rows,
        };
        layout.measure(fonts);
        layout
    }

    pub fn is_for(
        &self,
        rows: &Rc<Rows>,
        style: &Style,
        wrapped: Option<(Wrapped, f32)>,
        scale: f32,
    ) -> bool {
        Rc::ptr_eq(&self.rows, rows)
            && self.style == *style
            && self.wrapped == wrapped
            && self.scale == scale
    }

    fn face(&self) -> Face {
        face(&self.style, self.wrapped.map(|(wrapped, _)| wrapped))
    }

    fn line_height(&self) -> f32 {
        let wrapped = self.wrapped;
        wrapped.map_or(LINE, |(wrapped, _)| wrapped.line_height.into())
    }

    pub fn room(&self) -> f32 {
        self.wrapped.map_or(f32::MAX, |(_, room)| room)
    }

    pub fn height(&self) -> f32 {
        self.tops.last().copied().unwrap_or_default()
    }

    fn measure(&mut self, fonts: &Fonts) {
        let rows = self.rows.clone();
        let is_change = rows.form == Form::Change;
        let reach = fonts.reach(self.face());
        let usual = if is_change {
            reach.above + reach.below
        } else {
            self.line_height()
        };
        // Letters of ASCII are all as wide as a space then, and there is no need to shape each line.
        let samples = ["i", "M", "~", "0"].map(|letter| fonts.shape(letter, self.face()));
        let is_even = samples
            .iter()
            .all(|letter| f32::from(letter.width) == self.space);
        let (mut top, mut widest) = (0., 0_f32);
        for (at, row) in rows.rows.iter().enumerate() {
            self.tops.push(top);
            let even_width = row.text.len() as f32 * self.space;
            let is_known = is_even
                && even_width <= self.room()
                && row.text.bytes().all(|c| (b' '..=b'~').contains(&c));
            let (width, height) = if is_known {
                (even_width, usual)
            } else {
                let lines = self.draw(at, fonts).lines;
                let width = lines.iter().fold(0_f32, |most, line| most.max(line.width));
                let height = if is_change {
                    lines[0].height
                } else {
                    lines.len().max(1) as f32 * usual
                };
                (width, height)
            };
            widest = widest.max(width);
            top += match rows.form {
                Form::Change if row.text.is_empty() => 2. * BESIDE_CHANGED,
                Form::Change => height + 2. * BESIDE_CHANGED,
                _ if rows.has_height(row) => height,
                _ => 0.,
            };
        }
        self.tops.push(top);
        self.width = self.beside + widest;
    }

    fn color(&self, ink: &Ink) -> Hsla {
        match ink {
            Ink::Tone(Tone::Plain) => match self.wrapped {
                Some((wrapped, _)) => wrapped.color.into(),
                None => self.style.foreground,
            },
            Ink::Tone(Tone::Muted) => self.style.muted,
            Ink::Tone(Tone::Error) => self.style.error,
            Ink::Code(styles) => self.style.code_color(styles.as_ref()),
        }
    }

    fn look(&self, color: Hsla) -> Look {
        Look {
            face: self.face(),
            color,
            breaks_anywhere: self.wrapped.is_some(),
            ..self.style.look()
        }
    }

    fn set(&self, builder: Builder, fonts: &Fonts) -> Drawn {
        let setting = Setting {
            face: self.face(),
            line_height: (self.rows.form != Form::Change).then(|| self.line_height()),
            side: Side::Left,
        };
        let passage = Rc::new(builder.shape(fonts));
        let lines = passage.lines(self.room(), setting, fonts).into();
        Drawn { passage, lines }
    }

    fn draw(&self, at: usize, fonts: &Fonts) -> Drawn {
        if let Some(drawn) = self.drawn.borrow().get(&at) {
            return drawn.clone();
        }
        let row = &self.rows.rows[at];
        let mut builder = Builder::new(Spaces::Keep { is_colored: false });
        let mut start = 0;
        for (length, ink) in &row.pieces {
            let (end, look) = (start + length, self.look(self.color(ink)));
            let add = |builder: &mut Builder, range: Range<usize>| {
                let spot = Spot {
                    leaf: at,
                    at: range.start,
                };
                if !range.is_empty() {
                    builder.text(&row.text[range], look, spot);
                }
            };
            for changed in &row.changed {
                let part = changed.start.max(start)..changed.end.min(end);
                if part.is_empty() {
                    continue;
                }
                add(&mut builder, start..part.start);
                start = part.end;
                builder.framed(self.mark(row.kind), |builder| add(builder, part));
            }
            add(&mut builder, start..end);
            start = end;
        }
        if self.rows.form == Form::Text && at + 1 < self.rows.rows.len() {
            let spot = Spot {
                leaf: at,
                at: start,
            };
            builder.end_line(self.look(self.style.foreground), spot);
        }
        let drawn = self.set(builder, fonts);
        self.drawn.borrow_mut().insert(at, drawn.clone());
        drawn
    }

    fn mark(&self, kind: Kind) -> Frame {
        let color = match kind {
            Kind::Added => ADDED.alpha(0.4),
            _ => REMOVED.alpha(0.35),
        };
        Frame {
            color: color.into(),
            radius: 0.,
            beside: 0.,
            above: 0.,
        }
    }

    /// The lines that can be seen between two heights, for a listing that is so wide.
    pub fn page(&self, seen: Range<f32>, width: f32, fonts: &Fonts) -> Page {
        let first = self.tops.partition_point(|top| *top <= seen.start).max(1) - 1;
        let mut page = Page {
            height: self.height(),
            ..Page::default()
        };
        let rows = self.rows.rows.iter().enumerate().skip(first);
        for (at, row) in rows.take_while(|(at, _)| self.tops[*at] < seen.end) {
            let (top, bottom) = (self.tops[at], self.tops[at + 1]);
            // Chromium does not show that a line break is selected if an empty piece comes before it.
            let ends_empty = row.pieces.last().is_some_and(|(length, _)| *length == 0);
            let space = if ends_empty { 0. } else { self.space };
            let mut add = |drawn: Drawn, x: f32, y: f32, is_marker: bool| {
                page.texts.push(Placed {
                    item: SetText {
                        passage: drawn.passage,
                        lines: drawn.lines.to_vec(),
                        x,
                        y,
                        space,
                        reach: Reach::default(),
                        is_marker,
                    },
                    scrolled: None,
                });
            };
            if let Some(first) = self.rows.first {
                let number = format!("{:>1$}", first + at as i64, self.digits);
                let mut builder = Builder::new(Spaces::Keep { is_colored: false });
                let look = self.look(self.style.muted.opacity(0.6));
                builder.text(&number, look, Spot::default());
                add(self.set(builder, fonts), 0., top, true);
            }
            if self.rows.form == Form::Change {
                let ground = match row.kind {
                    Kind::Added => ADDED.alpha(0.15).into(),
                    Kind::Removed => REMOVED.alpha(0.1).into(),
                    Kind::Context | Kind::Header => self.style.quote_surface,
                };
                page.shapes.push(Placed {
                    item: Shape::Fill {
                        area: Area {
                            x: 0.,
                            y: top,
                            width,
                            height: bottom - top,
                        },
                        color: ground,
                        corners: Corners::default(),
                    },
                    scrolled: None,
                });
                if !row.text.is_empty() {
                    add(self.draw(at, fonts), 0., top + BESIDE_CHANGED, false);
                }
            } else if self.rows.form == Form::Text || !row.text.is_empty() {
                add(self.draw(at, fonts), self.beside, top, false);
            }
        }
        page
    }
}
