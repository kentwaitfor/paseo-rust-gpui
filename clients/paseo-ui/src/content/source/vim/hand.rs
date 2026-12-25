//! What Vim's keys do with an editor.

use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use gpui::{ClipboardItem, Context};
use paseo_content::source::buffer::{self, Edit, Kind, Selection, Side};
use paseo_content::source::commands::{self, Direction as Way};
use paseo_content::source::{Spot, Text};
use paseo_highlight::{Break, Part};
use paseo_vim::{
    Caret, Change, Direction, Editor, Indenting, Joins, Page, PlainKey, Selected, Tags, Token,
    Update,
};

use super::super::editing::MARGIN;
use super::super::keys::{Command, Erased, Goal};
use super::super::{Follows, Source};

/// An editor while a key does something in it.
pub(super) struct Hand<'a, 'cx> {
    source: RefCell<&'a mut Source>,
    cx: &'a mut Context<'cx, Source>,
    text: Arc<Text>,
    /// What has to be in sight. The original scrolls only once a key is done.
    revealed: Option<usize>,
    /// The caret starts to blink anew.
    has_moved: bool,
}

const fn way(direction: Direction) -> Way {
    match direction {
        Direction::Back => Way::Back,
        Direction::Ahead => Way::Ahead,
    }
}

const fn selection(selected: Selected) -> Selection {
    Selection {
        anchor: selected.anchor,
        head: selected.head,
    }
}

const fn kind(joins: Joins) -> Kind {
    match joins {
        Joins::AsTyped => Kind::Typing,
        Joins::Always => Kind::Always,
    }
}

impl<'a, 'cx> Hand<'a, 'cx> {
    pub fn new(source: &'a mut Source, cx: &'a mut Context<'cx, Source>) -> Self {
        // The last key may not be drawn yet.
        let revealed = source.follows.take().map(|follows| match follows {
            Follows::Place(place) => place,
            Follows::Caret | Follows::Selection => source.buffer.selection().head,
        });
        Self {
            text: source.buffer.text().clone(),
            source: RefCell::new(source),
            cx,
            revealed,
            has_moved: false,
        }
    }

    /// The key is done.
    pub fn finish(self) {
        let Self {
            source,
            cx,
            revealed,
            has_moved,
            ..
        } = self;
        let source = source.into_inner();
        source.follows = revealed.map(Follows::Place);
        if has_moved {
            source.light(cx);
        }
        cx.notify();
    }

    /// Lets the editor do something, and tells what that was.
    fn act(&mut self, command: Command) -> Update {
        let source = self.source.get_mut();
        source.act(command, self.cx);
        let update = source.keys.take_update();
        self.text = source.buffer.text().clone();
        source.follows = None;
        if update.selects || !update.changes.is_empty() {
            self.has_moved = true;
        }
        self.reveal(None);
        update
    }

    fn edit(&mut self, edit: Edit) -> Update {
        let now = self.now();
        let source = self.source.get_mut();
        source.buffer.edit(edit, now);
        self.edited()
    }

    fn edited(&mut self) -> Update {
        let source = self.source.get_mut();
        source.forget_way();
        let changes = source.follow_steps();
        self.text = source.buffer.text().clone();
        self.has_moved = true;
        // A place that has to be seen goes along.
        if let Some(place) = &mut self.revealed {
            let moved: Vec<_> = changes.iter().map(change).collect();
            *place = buffer::moved(*place, &moved, Side::After);
        }
        Update {
            changes,
            selects: true,
        }
    }

    /// How far it is scrolled once everything is in sight that has to be.
    fn settled(&self) -> f64 {
        let spot = self.revealed.and_then(|place| self.spot(place));
        let source = self.source.borrow();
        let (scroll, view) = (source.scroll, source.view());
        let top = match spot {
            Some(spot) if spot.top < scroll + MARGIN => spot.top - MARGIN,
            Some(spot) if spot.bottom > scroll + view - MARGIN => spot.bottom - view + MARGIN,
            _ => scroll,
        };
        top.clamp(0., source.most())
    }

    /// Where a place in a row is drawn, from the corner of the text.
    fn placed(&self, spot: Spot) -> Option<paseo_vim::Spot> {
        let mut source = self.source.borrow_mut();
        let indent = f64::from(source.indent());
        source.measuring(self.cx, |_, laid, ruler| {
            laid.document.measure_at(spot.place, ruler);
            let (x, y) = laid.document.position(spot);
            let (above, high) = laid.letters;
            let top = y + f64::from(above);
            paseo_vim::Spot {
                left: x + indent,
                top,
                bottom: top + f64::from(high),
            }
        })
    }

    /// The place between letters that is closest. Everything from `from` to there is measured.
    fn nearest(&self, x: f64, y: f64, from: f64) -> Option<Spot> {
        let mut source = self.source.borrow_mut();
        let indent = f64::from(source.indent());
        source.measuring(self.cx, |_, laid, ruler| {
            let document = &mut laid.document;
            let around = document.setting().around;
            if y < around {
                Spot::at(0)
            } else if y > document.height() - around {
                Spot::at(document.text().whole().len())
            } else {
                document.reach(x - indent, y, from, ruler)
            }
        })
    }

    fn height(&self) -> f64 {
        let source = self.source.borrow();
        source
            .laid
            .as_ref()
            .map_or(0., |laid| laid.document.height())
    }
}

fn change(change: &Change) -> buffer::Change {
    buffer::Change::new(change.range.clone(), &*change.added)
}

impl Editor for Hand<'_, '_> {
    fn text(&self) -> &str {
        self.text.whole()
    }

    fn line_count(&self) -> usize {
        self.text.line_count()
    }

    fn line_range(&self, line: usize) -> Range<usize> {
        self.text.range(line)
    }

    fn line_at(&self, place: usize) -> usize {
        self.text.line_at(place)
    }

    fn selected(&self) -> Selected {
        let Selection { anchor, head } = self.source.borrow().buffer.selection();
        Selected { anchor, head }
    }

    fn can_change(&self) -> bool {
        self.source.borrow().is_editable
    }

    fn select(&mut self, selected: Selected) {
        let source = self.source.get_mut();
        source.buffer.select(selection(selected));
        source.buffer.part();
        source.forget_way();
        source.side = Some(Way::Ahead);
        self.has_moved = true;
    }

    fn change(&mut self, changes: &[Change], selected: Option<Selected>, joins: Joins) {
        let changes: Vec<_> = changes.iter().map(change).collect();
        let now = self.source.borrow().buffer.selection();
        let along = || now.moved(&changes, Side::Before);
        self.edit(Edit {
            selection: selected.map_or_else(along, selection),
            changes,
            kind: kind(joins),
        });
    }

    fn undo(&mut self) -> Update {
        if !self.source.get_mut().buffer.undo() {
            return Update::default();
        }
        let update = self.edited();
        self.reveal(None);
        update
    }

    fn redo(&mut self) -> Update {
        if !self.source.get_mut().buffer.redo() {
            return Update::default();
        }
        let update = self.edited();
        self.reveal(None);
        update
    }

    fn indent(&mut self, indenting: Indenting) -> Update {
        let text = self.text.clone();
        let source = self.source.get_mut();
        let selection = source.buffer.selection();
        let edit = match indenting {
            Indenting::More => commands::indent_more(&text, selection),
            Indenting::Less => commands::indent_less(&text, selection),
            Indenting::Anew => {
                let indent = |place| source.line_indent(place, Break::None, self.cx);
                let edit = commands::indent_lines(&text, selection, indent);
                return edit.map_or_else(Update::default, |edit| self.edit(edit));
            }
        };
        if let Some(edit) = edit {
            return self.edit(edit);
        }
        self.select(self.selected());
        self.source.get_mut().side = None;
        Update {
            changes: Vec::new(),
            selects: true,
        }
    }

    fn break_line(&mut self, joins: Joins) -> Update {
        let source = self.source.get_mut();
        let selection = source.buffer.selection();
        let broken = source.break_line(selection, self.cx);
        let edit = commands::break_line(&self.text, selection, broken);
        let update = self.edit(Edit {
            kind: kind(joins),
            ..edit
        });
        self.reveal(None);
        update
    }

    fn press(&mut self, key: PlainKey) -> Update {
        self.act(match key {
            PlainKey::Left => Command::Go(Goal::Letter(Way::Back)),
            PlainKey::Right => Command::Go(Goal::Letter(Way::Ahead)),
            PlainKey::Up => Command::Go(Goal::Row(Way::Back)),
            PlainKey::Down => Command::Go(Goal::Row(Way::Ahead)),
            PlainKey::Backspace => Command::Delete(Erased::Letter(Way::Back)),
            PlainKey::Delete => Command::Delete(Erased::Letter(Way::Ahead)),
        })
    }

    fn go_to_row_edge(&mut self, direction: Direction) -> Update {
        self.act(Command::Go(Goal::RowEdge(way(direction))))
    }

    fn token(&self, place: usize) -> Token {
        let mut source = self.source.borrow_mut();
        let part = source.syntax(self.cx).map(|syntax| syntax.part(place));
        match part.unwrap_or(Part::Other) {
            Part::Comment => Token::Comment,
            Part::Text => Token::Text,
            Part::Other => Token::Other,
        }
    }

    fn matching_bracket(&self, place: usize, direction: Direction) -> Option<Range<usize>> {
        let mut source = self.source.borrow_mut();
        let syntax = source.syntax(self.cx)?;
        syntax.beyond_bracket(place, direction == Direction::Ahead)
    }

    fn tags(&self, place: usize) -> Option<Tags> {
        let mut source = self.source.borrow_mut();
        let element = source.syntax(self.cx)?.element(place)?;
        Some(Tags {
            open: element.open,
            close: element.close,
        })
    }

    fn spot(&self, place: usize) -> Option<paseo_vim::Spot> {
        self.placed(Spot::at(place))
    }

    fn place_at(&self, x: f64, y: f64) -> Option<usize> {
        let last = self.text.range(self.text.line_count() - 1);
        let (line, around) = {
            let source = self.source.borrow();
            let setting = source.laid.as_ref()?.document.setting();
            (setting.line_height, setting.around)
        };
        let bottom = self.height() - around;
        let is_last = (bottom - line..=bottom).contains(&y);
        if last.is_empty() && is_last && last.end > 0 {
            return None;
        }
        Some(self.nearest(x, y, y)?.place)
    }

    fn beside(&self, caret: Caret, direction: Direction, distance: Option<f64>) -> Caret {
        let is_ahead = direction == Direction::Ahead;
        let edge = if is_ahead { self.text.whole().len() } else { 0 };
        let stays = Caret {
            wanted: None,
            ..caret
        };
        let spot = Spot {
            place: caret.place,
            ends_row: caret.ends_row,
        };
        let Some(spot) = self.placed(spot).filter(|_| caret.place != edge) else {
            return stays;
        };
        let wanted = caret.wanted.unwrap_or(spot.left);
        let (start, sign) = if is_ahead {
            (spot.bottom, 1.)
        } else {
            (spot.top, -1.)
        };
        let half = ((spot.bottom - spot.top) / 2.).floor().max(1.);
        let mut reach = distance.unwrap_or(half);
        loop {
            let y = start + reach * sign;
            let Some(to) = self.nearest(wanted, y, start) else {
                return stays;
            };
            let to_wanted = |wanted| Caret {
                place: to.place,
                ends_row: to.ends_row,
                wanted,
            };
            if y < 0. || y > self.height() {
                return to_wanted(None);
            }
            let Some(spot) = self.placed(to) else {
                return stays;
            };
            let middle = f64::midpoint(spot.top, spot.bottom);
            if (middle - start) * sign > 0. {
                return to_wanted(Some(wanted));
            }
            reach += half;
        }
    }

    fn page(&self) -> Page {
        let top = self.settled();
        let source = self.source.borrow();
        let laid = source.laid.as_ref();
        let corner = source.origin;
        let gutter = laid.map_or(0., |laid| laid.gutter);
        Page {
            left: source.sideways,
            top,
            height: source.view(),
            whole_height: source.view() + f64::from(source.below),
            line_height: laid.map_or(1., |laid| laid.document.setting().line_height),
            corner: (
                f64::from(corner.x) + f64::from(gutter) - source.sideways,
                f64::from(corner.y) - top,
            ),
        }
    }

    fn scroll_to(&mut self, left: Option<f64>, top: Option<f64>) {
        let settled = self.settled();
        self.revealed = None;
        let source = self.source.get_mut();
        source.scroll = top.unwrap_or(settled);
        source.sideways = left.unwrap_or(source.sideways);
        source.keep_in_page();
    }

    fn reveal(&mut self, place: Option<usize>) {
        let head = self.source.get_mut().buffer.selection().head;
        self.revealed = Some(place.unwrap_or(head));
    }

    fn copy(&mut self, text: &str) {
        self.cx
            .write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    }

    fn now(&self) -> Duration {
        (self.source.borrow().clock)(self.cx)
    }
}
