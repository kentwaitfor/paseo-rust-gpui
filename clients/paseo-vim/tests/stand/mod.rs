//! An editor without a window, for text that is not in any language. Its letters are as wide as they were in the browser.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;

use paseo_content::diff::Ruler;
use paseo_content::source::buffer::{self, Buffer, Edit, Kind, Selection, Side, Step};
use paseo_content::source::commands::{self, Broken, Indent};
use paseo_content::source::{Document, Setting, Spot, Text};
use paseo_vim::{
    Caret, Change, Direction, Editor, Indenting, Joins, KeyPress, Page, PlainKey, Selected, Tags,
    Token, Update,
};
use serde::Deserialize;

/// Above the first line and below the last one.
const AROUND: f64 = 16.0;
/// A place that is shown is so far from the edge.
const MARGIN: f64 = 5.0;
const BRACKETS: &str = "()[]{}";

/// What a browser measured.
#[derive(Debug, Clone, Deserialize)]
pub struct Letters {
    left: f64,
    top: f64,
    height: f64,
    line: f64,
    corner: (f64, f64),
    widths: HashMap<char, f64>,
}

impl Ruler for Letters {
    fn width(&self, text: &str) -> f64 {
        let width = |letter: char| self.widths.get(&letter).unwrap_or(&self.widths[&'M']);
        text.chars().map(width).sum()
    }
}

pub struct Stand {
    letters: Letters,
    buffer: Buffer,
    document: RefCell<Document>,
    /// Which side of its place the caret is on, if something said so. A key that leaves both as they are does nothing.
    side: Option<Direction>,
    /// Where the caret wants to be in every row, once it went up or down.
    wanted: Option<f64>,
    scroll: f64,
    /// What has to be in sight. The original scrolls only once a key is done.
    revealed: Option<usize>,
    /// How high the part is that can be seen.
    view: f64,
    pub now: Duration,
    pub clipboard: String,
}

impl Stand {
    pub fn new(text: &str, letters: &Letters) -> Self {
        let buffer = Buffer::new(Text::new(text.into()).into());
        Self {
            document: RefCell::new(measured(&buffer, letters)),
            letters: letters.clone(),
            buffer,
            side: None,
            wanted: None,
            scroll: 0.0,
            revealed: None,
            view: 208.0,
            now: Duration::ZERO,
            clipboard: String::new(),
        }
    }

    /// The row for commands takes some of the room.
    pub fn see(&mut self, view: f64) {
        self.view = view;
        self.scroll = self.scroll.min(self.lowest());
        self.scroll = self.settled();
        self.revealed = None;
    }

    pub const fn scroll(&self) -> f64 {
        self.scroll
    }

    /// How far it is scrolled once everything is in sight that has to be.
    fn settled(&self) -> f64 {
        let Some(spot) = self.revealed.and_then(|place| self.spot(place)) else {
            return self.scroll;
        };
        let top = if spot.top < self.scroll + MARGIN {
            spot.top - MARGIN
        } else if spot.bottom > self.scroll + self.view - MARGIN {
            spot.bottom - self.view + MARGIN
        } else {
            self.scroll
        };
        top.clamp(0.0, self.lowest())
    }

    /// The place between letters that is closest.
    fn nearest(&self, x: f64, y: f64) -> usize {
        let document = self.document.borrow();
        if y < AROUND {
            0
        } else if y > document.height() - AROUND {
            self.text().len()
        } else {
            document.hit(x - self.letters.left, y).spot.place
        }
    }

    fn edit(&mut self, edit: Option<Edit>) -> Update {
        let Some(edit) = edit else {
            return Update::default();
        };
        self.side = None;
        self.wanted = None;
        self.buffer.edit(edit, self.now);
        self.edited(true)
    }

    fn edited(&mut self, selects: bool) -> Update {
        let steps = self.buffer.take_steps();
        self.document = RefCell::new(measured(&self.buffer, &self.letters));
        self.scroll = self.scroll.clamp(0.0, self.lowest());
        let changes = steps.into_iter().flat_map(|Step { changes, .. }| changes);
        let change = |change: buffer::Change| Change {
            range: change.range,
            added: change.added,
        };
        Update {
            changes: changes.map(change).collect(),
            selects,
        }
    }

    fn lowest(&self) -> f64 {
        (self.document.borrow().height() - self.view).max(0.0)
    }

    fn go(&mut self, to: usize, side: Direction) -> Update {
        if self.buffer.selection() == Selection::at(to) && self.side == Some(side) {
            return Update::default();
        }
        let update = self.point(Selected::at(to));
        self.side = Some(side);
        self.reveal(None);
        update
    }

    /// What the editor does with a key that Vim leaves alone.
    pub fn press_key(&mut self, press: &KeyPress) -> Update {
        let (text, selection) = (self.buffer.text().clone(), self.buffer.selection());
        let plain = match press.key.as_str() {
            "a" if press.ctrl => {
                let head = text.whole().len();
                return self.point(Selected { anchor: 0, head });
            }
            "[" if press.ctrl => return self.indent(Indenting::Less),
            "]" if press.ctrl => return self.indent(Indenting::More),
            _ if press.ctrl || press.alt || press.meta => return Update::default(),
            "ArrowLeft" => PlainKey::Left,
            "ArrowRight" => PlainKey::Right,
            "ArrowUp" => PlainKey::Up,
            "ArrowDown" => PlainKey::Down,
            "Backspace" => PlainKey::Backspace,
            "Delete" => PlainKey::Delete,
            "Enter" => {
                let edit = broken(&text, selection);
                let update = self.edit(Some(edit));
                self.reveal(None);
                return update;
            }
            "Tab" => {
                let update = self.edit(commands::indent_more(&text, selection));
                return update;
            }
            "Home" => return self.go_to_row_edge(Direction::Back),
            "End" => return self.go_to_row_edge(Direction::Ahead),
            key if key.chars().count() == 1 => {
                self.side = None;
                self.wanted = None;
                self.buffer.write(None, key, Kind::Typing, self.now);
                let update = self.edited(true);
                self.reveal(None);
                return update;
            }
            _ => return Update::default(),
        };
        self.press(plain)
    }

    pub fn paste(&mut self, pasted: &str) -> Update {
        let text = self.buffer.text().clone();
        let edit = commands::paste(&text, self.buffer.selection(), pasted, false);
        let update = self.edit(Some(edit));
        self.reveal(None);
        update
    }

    pub fn point(&mut self, selected: Selected) -> Update {
        self.side = None;
        self.wanted = None;
        self.buffer.select(selection(selected));
        self.buffer.part();
        Update {
            changes: Vec::new(),
            selects: true,
        }
    }
}

/// Without a language, a line is as far in as the one before, but not at the very start.
fn broken(text: &Text, selection: Selection) -> Edit {
    let is_first = selection.range().start == 0;
    let indent = is_first.then_some(Indent {
        like: 0..0,
        steps: 0,
    });
    let at = selection.head;
    let whole = text.whole();
    let is_between = selection.is_empty()
        && ["()", "[]", "{}"]
            .iter()
            .any(|pair| whole[..at].ends_with(&pair[..1]) && whole[at..].starts_with(&pair[1..]));
    let broken = Broken {
        indent,
        between: is_between.then_some(at..at),
    };
    commands::break_line(text, selection, broken)
}

fn measured(buffer: &Buffer, letters: &Letters) -> Document {
    let setting = Setting {
        line_height: letters.line,
        around: AROUND,
        wrap: None,
    };
    let mut document = Document::new(buffer.text().clone(), setting, letters);
    document.settle(&mut 0.0, 1e6, 0.0..1e6, letters);
    document
}

const fn selection(selected: Selected) -> Selection {
    Selection {
        anchor: selected.anchor,
        head: selected.head,
    }
}

const fn way(direction: Direction) -> commands::Direction {
    match direction {
        Direction::Back => commands::Direction::Back,
        Direction::Ahead => commands::Direction::Ahead,
    }
}

impl Editor for Stand {
    fn text(&self) -> &str {
        self.buffer.text().whole()
    }

    fn line_count(&self) -> usize {
        self.buffer.text().line_count()
    }

    fn line_range(&self, line: usize) -> Range<usize> {
        self.buffer.text().range(line)
    }

    fn line_at(&self, place: usize) -> usize {
        self.buffer.text().line_at(place)
    }

    fn selected(&self) -> Selected {
        let Selection { anchor, head } = self.buffer.selection();
        Selected { anchor, head }
    }

    fn can_change(&self) -> bool {
        true
    }

    fn select(&mut self, selected: Selected) {
        self.side = Some(Direction::Ahead);
        self.wanted = None;
        self.buffer.select(selection(selected));
        self.buffer.part();
    }

    fn change(&mut self, changes: &[Change], selected: Option<Selected>, joins: Joins) {
        let change = |change: &Change| buffer::Change::new(change.range.clone(), &*change.added);
        let changes: Vec<_> = changes.iter().map(change).collect();
        let along = || self.buffer.selection().moved(&changes, Side::Before);
        let edit = Edit {
            selection: selected.map_or_else(along, selection),
            changes,
            kind: match joins {
                Joins::AsTyped => Kind::Typing,
                Joins::Always => Kind::Always,
            },
        };
        self.edit(Some(edit));
    }

    fn undo(&mut self) -> Update {
        if !self.buffer.undo() {
            return Update::default();
        }
        let update = self.edited(true);
        self.reveal(None);
        update
    }

    fn redo(&mut self) -> Update {
        if !self.buffer.redo() {
            return Update::default();
        }
        let update = self.edited(true);
        self.reveal(None);
        update
    }

    fn indent(&mut self, indenting: Indenting) -> Update {
        let (text, selection) = (self.buffer.text().clone(), self.buffer.selection());
        let edit = match indenting {
            Indenting::More => commands::indent_more(&text, selection),
            Indenting::Less => commands::indent_less(&text, selection),
            Indenting::Anew => {
                let spaces = text.line(0).len() - text.line(0).trim_start().len();
                if spaces == 0 || selection.range().start > text.range(0).end {
                    return Update::default();
                }
                // At the very start it knows that nothing is around the text.
                let changes = vec![buffer::Change::new(0..spaces, "")];
                Some(Edit {
                    selection: selection.moved(&changes, Side::After),
                    changes,
                    kind: Kind::Other,
                })
            }
        };
        match edit {
            Some(edit) => self.edit(Some(edit)),
            None => self.point(self.selected()),
        }
    }

    fn break_line(&mut self, joins: Joins) -> Update {
        let text = self.buffer.text().clone();
        let edit = broken(&text, self.buffer.selection());
        let kind = match joins {
            Joins::AsTyped => Kind::Typing,
            Joins::Always => Kind::Always,
        };
        let update = self.edit(Some(Edit { kind, ..edit }));
        self.reveal(None);
        update
    }

    fn press(&mut self, key: PlainKey) -> Update {
        let (text, selected) = (self.buffer.text().clone(), self.buffer.selection());
        let (direction, deletes, by_row) = match key {
            PlainKey::Left => (Direction::Back, false, false),
            PlainKey::Right => (Direction::Ahead, false, false),
            PlainKey::Up => (Direction::Back, false, true),
            PlainKey::Down => (Direction::Ahead, false, true),
            PlainKey::Backspace => (Direction::Back, true, false),
            PlainKey::Delete => (Direction::Ahead, true, false),
        };
        if deletes {
            let to = match direction {
                Direction::Back => commands::backspace(&text, selected.head),
                Direction::Ahead => commands::beside_letter(&text, selected.head, way(direction)),
            };
            let update = self.edit(commands::delete(selected, to));
            if !update.changes.is_empty() {
                self.side = Some(direction);
            }
            self.reveal(None);
            return update;
        }
        let mut wanted = None;
        let to = if !selected.is_empty() {
            let range = selected.range();
            match direction {
                Direction::Back => range.start,
                Direction::Ahead => range.end,
            }
        } else if by_row {
            let caret = Caret {
                place: selected.head,
                ends_row: false,
                wanted: self.wanted,
            };
            let caret = self.beside(caret, direction, None);
            wanted = caret.wanted;
            caret.place
        } else {
            commands::beside_letter(&text, selected.head, way(direction))
        };
        // It is on the side of the letter that it went over.
        let side = match direction {
            Direction::Back => Direction::Ahead,
            Direction::Ahead => Direction::Back,
        };
        if to == selected.head && selected.is_empty() && !by_row {
            return Update::default();
        }
        let update = self.go(to, side);
        self.wanted = wanted;
        update
    }

    fn go_to_row_edge(&mut self, direction: Direction) -> Update {
        let text = self.buffer.text().clone();
        let at = self.buffer.selection().head;
        let line = text.line_at(at);
        let to = match direction {
            Direction::Back => commands::line_start(&text, line, at),
            Direction::Ahead => text.range(line).end,
        };
        let side = match direction {
            Direction::Back => Direction::Ahead,
            Direction::Ahead => Direction::Back,
        };
        self.go(to, side)
    }

    fn token(&self, _: usize) -> Token {
        Token::Other
    }

    fn matching_bracket(&self, place: usize, direction: Direction) -> Option<Range<usize>> {
        let kind = |letter| BRACKETS.find(letter);
        let is_ahead = direction == Direction::Ahead;
        let start = if is_ahead {
            place
        } else {
            place.checked_sub(1)?
        };
        let first = self.text().get(start..)?.chars().next();
        kind(first?).filter(|first| (first % 2 == 0) == is_ahead)?;
        let mut depth = 0;
        let mut meets = |(at, letter): (usize, char)| {
            let opens = (kind(letter)? % 2 == 0) == is_ahead;
            depth += if opens { 1 } else { -1 };
            (depth == 0).then_some(at..at + 1)
        };
        if is_ahead {
            let mut letters = self.text()[place..].char_indices();
            letters.find_map(|(at, letter)| meets((place + at, letter)))
        } else {
            self.text()[..place].char_indices().rev().find_map(meets)
        }
    }

    fn tags(&self, _: usize) -> Option<Tags> {
        None
    }

    fn spot(&self, place: usize) -> Option<paseo_vim::Spot> {
        let (x, y) = self.document.borrow().position(Spot::at(place));
        let top = y + self.letters.top - AROUND;
        Some(paseo_vim::Spot {
            left: x + self.letters.left,
            top,
            bottom: top + self.letters.height,
        })
    }

    fn place_at(&self, x: f64, y: f64) -> Option<usize> {
        let end = self.text().len();
        let is_empty = self.line_range(self.line_count() - 1).is_empty();
        let bottom = self.document.borrow().height() - AROUND;
        let is_last = (bottom - self.letters.line..=bottom).contains(&y);
        (!is_empty || !is_last || end == 0).then(|| self.nearest(x, y))
    }

    fn beside(&self, caret: Caret, direction: Direction, distance: Option<f64>) -> Caret {
        let is_ahead = direction == Direction::Ahead;
        let edge = if is_ahead { self.text().len() } else { 0 };
        if caret.place == edge {
            return Caret {
                wanted: None,
                ..caret
            };
        }
        let spot = self.spot(caret.place).unwrap();
        let wanted = caret.wanted.unwrap_or(spot.left);
        let (start, sign) = if is_ahead {
            (spot.bottom, 1.0)
        } else {
            (spot.top, -1.0)
        };
        let half = (self.letters.height / 2.0).floor();
        let mut reach = distance.unwrap_or(half);
        loop {
            let y = start + reach * sign;
            let place = self.nearest(wanted, y);
            let to = |wanted| Caret {
                place,
                ends_row: false,
                wanted,
            };
            if y < 0.0 || y > self.document.borrow().height() {
                return to(None);
            }
            let spot = self.spot(place).unwrap();
            let middle = f64::midpoint(spot.top, spot.bottom);
            if (middle - start) * sign > 0.0 {
                return to(Some(wanted));
            }
            reach += half;
        }
    }

    fn page(&self) -> Page {
        Page {
            left: 0.0,
            top: self.settled(),
            height: self.view,
            whole_height: 208.0,
            line_height: self.letters.line,
            corner: self.letters.corner,
        }
    }

    fn scroll_to(&mut self, _: Option<f64>, top: Option<f64>) {
        self.scroll = self.settled();
        self.revealed = None;
        if let Some(top) = top {
            self.scroll = top.clamp(0.0, self.lowest());
        }
    }

    fn reveal(&mut self, place: Option<usize>) {
        self.revealed = Some(place.unwrap_or(self.buffer.selection().head));
    }

    fn copy(&mut self, text: &str) {
        text.clone_into(&mut self.clipboard);
    }

    fn now(&self) -> Duration {
        self.now
    }
}
