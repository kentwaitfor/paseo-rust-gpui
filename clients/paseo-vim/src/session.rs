//! What the keys do to an editor, in the terms of the original: lines, columns and operations.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crate::editor::{Change, Direction, Editor, Joins, PlainKey, Selected, Update};
use crate::keymap::Shape;
use crate::pattern::Pattern;
use crate::places::{Lost, Mark, Pos, Sel, moved};
use crate::registers::Inserted;
use crate::state::{Fault, Forgotten, Input, LastSelection, Mode, Outcome, Shared, State, Vim};
use crate::units::{self, FAR, Line, is_first_half, is_second_half};

/// Matches are shown so long after the last letter was typed.
const HIGHLIGHT_DELAY: Duration = Duration::from_millis(50);

/// Several changes that count as one.
#[derive(Debug, Default)]
struct Operation {
    depth: u32,
    /// A key started it.
    is_vim: bool,
    /// What was added, in the order in which it happened.
    texts: Vec<String>,
    has_change: bool,
    change_start: Option<usize>,
    listeners: Option<u32>,
    caret_moved: bool,
}

pub struct Session<'a> {
    pub shared: &'a mut Shared,
    pub vim: &'a mut Vim,
    pub editor: &'a mut dyn Editor,
    operation: Option<Operation>,
    /// How deep commands call each other.
    pub depth: u32,
}

/// Several ranges, of which the editor can keep one only.
#[derive(Debug, Clone, Default)]
pub struct Ranges {
    pub all: Vec<Sel>,
    pub primary: usize,
}

impl<'a> Session<'a> {
    pub fn new(shared: &'a mut Shared, vim: &'a mut Vim, editor: &'a mut dyn Editor) -> Self {
        Self {
            shared,
            vim,
            editor,
            operation: None,
            depth: 0,
        }
    }

    // Lines and places.

    pub fn last_line(&self) -> i64 {
        self.editor.line_count() as i64 - 1
    }

    pub fn is_line(&self, line: i64) -> bool {
        (0..=self.last_line()).contains(&line)
    }

    fn line_text(&self, line: i64) -> &str {
        if self.is_line(line) {
            &self.editor.text()[self.editor.line_range(line as usize)]
        } else {
            ""
        }
    }

    /// Lines that are not there are empty.
    pub fn line(&self, line: i64) -> Line {
        Line::new(self.line_text(line))
    }

    pub fn line_string(&self, line: i64) -> String {
        self.line_text(line).to_owned()
    }

    pub fn is_empty_line(&self, line: i64) -> bool {
        self.line_text(line).is_empty()
    }

    pub fn line_len(&self, line: i64) -> i64 {
        units::count(self.line_text(line))
    }

    pub fn text_start(&self, line: i64) -> i64 {
        self.line(line).text_start()
    }

    pub fn index(&self, pos: Pos) -> usize {
        let (line, ch) = if pos.line < 0 {
            (0, 0)
        } else if pos.line > self.last_line() {
            (self.last_line(), FAR)
        } else {
            (pos.line, pos.ch)
        };
        self.editor.line_range(line as usize).start + units::bytes(self.line_text(line), ch)
    }

    pub fn pos(&self, at: usize) -> Pos {
        let line = self.editor.line_at(at);
        let start = self.editor.line_range(line).start;
        Pos::new(line as i64, units::count(&self.editor.text()[start..at]))
    }

    /// Goes to a place that is inside the text.
    pub fn within(&self, pos: Pos) -> Pos {
        self.pos(self.index(pos))
    }

    pub fn range_text(&self, from: Pos, to: Pos) -> String {
        let (from, to) = (self.index(from), self.index(to));
        let text = self.editor.text();
        text.get(from..to).unwrap_or_default().to_owned()
    }

    /// Keeps the caret on a letter, or behind the last one where that is allowed.
    pub fn clip(&self, pos: Pos, from: Option<Pos>) -> Pos {
        let state = &self.vim.state;
        let goes_behind = state.is_inserting || state.is_visual;
        let line = pos.line.clamp(0, self.last_line());
        let text = self.line(line);
        let most = text.len() - 1 + i64::from(goes_behind);
        let mut ch = pos.ch.max(0).min(most);
        if text.at(ch).is_some_and(is_second_half) {
            let is_before = from.is_some_and(|from| from.line == line && from.ch > ch);
            ch += if is_before { -1 } else { 1 };
            if ch > most {
                ch -= 2;
            }
        }
        Pos::new(line, ch)
    }

    /// Takes in the whole of a letter that needs two units.
    pub fn whole_letters(&self, start: Pos, mut end: Pos) -> Pos {
        if start.line == end.line && start.ch >= end.ch - 1 {
            let first = self.line(start.line).at(start.ch);
            if first.is_some_and(is_first_half) {
                end.ch += 1;
            }
        }
        end
    }

    // What is selected.

    pub fn head(&self) -> Pos {
        self.pos(self.editor.selected().head)
    }

    pub fn anchor(&self) -> Pos {
        self.pos(self.editor.selected().anchor)
    }

    pub fn selection(&self) -> Sel {
        Sel::new(self.anchor(), self.head())
    }

    pub fn is_selected(&self) -> bool {
        !self.editor.selected().is_empty()
    }

    pub fn selected_text(&self) -> String {
        self.editor.text()[self.editor.selected().range()].to_owned()
    }

    pub fn select(&mut self, selected: Selected) {
        self.editor.select(selected);
        self.updated(&Update {
            changes: Vec::new(),
            selects: true,
        });
    }

    pub fn set_caret(&mut self, pos: Pos) {
        let is_alone = self.operation.is_none();
        self.select(Selected::at(self.index(pos)));
        if is_alone {
            self.editor.reveal(None);
        }
    }

    pub fn select_ranges(&mut self, ranges: &Ranges) {
        let places = ranges.all.iter().map(|sel| Selected {
            anchor: self.index(sel.anchor),
            head: self.index(sel.head),
        });
        if let Some(selected) = main_of(places.collect(), ranges.primary) {
            self.select(selected);
        }
    }

    pub fn select_one(&mut self, sel: Sel) {
        self.select_ranges(&Ranges {
            all: vec![sel],
            primary: 0,
        });
    }

    /// What the editor selects for something that is selected with keys.
    pub fn ranges(&self, sel: Sel, shape: Shape, exclusive: bool) -> Ranges {
        let Sel {
            mut anchor,
            mut head,
        } = sel;
        let is_backward = sel.is_backward();
        match shape {
            Shape::Letters => {
                head.ch += i64::from(!exclusive && !is_backward);
                anchor.ch += i64::from(is_backward);
            }
            Shape::Lines if is_backward => {
                head.ch = 0;
                anchor.ch = self.line_len(anchor.line);
            }
            Shape::Lines => {
                anchor.ch = 0;
                head.line = head.line.min(self.last_line());
                head.ch = self.line_len(head.line);
            }
            Shape::Block => {
                let (top, bottom) = (anchor.line.min(head.line), anchor.line.max(head.line));
                let (mut from, mut to) = (anchor.ch, head.ch);
                *if from < to { &mut to } else { &mut from } += 1;
                let range = |line| Sel::new(Pos::new(line, from), Pos::new(line, to));
                let last = (bottom - top) as usize;
                return Ranges {
                    all: (top..=bottom).map(range).collect(),
                    primary: if head.line == top { 0 } else { last },
                };
            }
        }
        Ranges {
            all: vec![Sel::new(anchor, head)],
            primary: 0,
        }
    }

    /// Selects in the editor what is selected with keys.
    pub fn show_selection(&mut self) {
        let state = &self.vim.state;
        let ranges = self.ranges(state.sel, state.shape(), false);
        self.select_ranges(&ranges);
    }

    // Changes.

    pub fn replace(&mut self, text: &str, from: Pos, to: Pos) {
        let (from, to) = (self.index(from), self.index(to));
        self.replace_places(text, from, to);
    }

    pub fn replace_places(&mut self, text: &str, from: usize, to: usize) {
        self.apply(
            Change {
                range: from.min(to)..from.max(to),
                added: with_line_feeds(text),
            },
            None,
        );
    }

    /// Writes over what is selected. The caret goes behind it.
    pub fn replace_selection(&mut self, text: &str) {
        let range = self.editor.selected().range();
        let added = with_line_feeds(text);
        let caret = Selected::at(range.start + added.len());
        self.apply(Change { range, added }, Some(caret));
    }

    /// The same, but the caret goes where the change leaves it.
    pub fn exchange_selection(&mut self, text: &str) {
        let range = self.editor.selected().range();
        self.replace_places(text, range.start, range.end);
    }

    fn apply(&mut self, change: Change, selected: Option<Selected>) {
        if !self.editor.can_change() {
            return;
        }
        let is_nothing = change.range.is_empty() && change.added.is_empty();
        let changes: Vec<_> = (!is_nothing).then_some(change).into_iter().collect();
        if changes.is_empty() {
            if let Some(selected) = selected {
                self.select(selected);
            }
            return;
        }
        self.editor.change(&changes, selected, self.joins());
        self.updated(&Update {
            changes,
            selects: selected.is_some(),
        });
    }

    fn joins(&self) -> Joins {
        match &self.operation {
            Some(operation) if !operation.has_change => Joins::AsTyped,
            _ => Joins::Always,
        }
    }

    pub fn break_line(&mut self) {
        if self.editor.can_change() {
            let update = self.editor.break_line(self.joins());
            self.updated(&update);
        }
    }

    /// Lets the editor do something of its own.
    pub fn run(&mut self, act: impl FnOnce(&mut dyn Editor) -> Update) {
        let update = act(self.editor);
        self.updated(&update);
    }

    pub fn press_plain(&mut self, key: PlainKey) {
        self.run(|editor| editor.press(key));
    }

    pub fn walk_history(&mut self, direction: Direction) {
        if let Some(operation) = &mut self.operation {
            operation.change_start = None;
        }
        self.run(|editor| match direction {
            Direction::Back => editor.undo(),
            Direction::Ahead => editor.redo(),
        });
        let start = self
            .operation
            .as_ref()
            .and_then(|operation| operation.change_start);
        if let Some(start) = start {
            self.select(Selected::at(start));
        }
    }

    // Operations.

    pub fn operate<T>(&mut self, is_vim: bool, act: impl FnOnce(&mut Self) -> T) -> T {
        let operation = self.operation.get_or_insert_default();
        operation.depth += 1;
        operation.is_vim |= is_vim;
        let result = act(self);
        if let Some(operation) = &mut self.operation {
            operation.depth -= 1;
            if operation.depth == 0 {
                self.end_operation();
            }
        }
        result
    }

    /// The text or what is selected is something else now.
    pub fn updated(&mut self, update: &Update) {
        if !update.changes.is_empty() {
            self.follow(&update.changes);
        }
        if update.selects {
            self.operation.get_or_insert_default().caret_moved = true;
        }
        if self
            .operation
            .as_ref()
            .is_some_and(|operation| !operation.is_vim)
        {
            self.end_operation();
        }
    }

    fn follow(&mut self, changes: &[Change]) {
        if let Some(all) = &mut self.vim.line_changes {
            all.push(changes.to_vec());
        }
        let mut marks = std::mem::take(&mut self.vim.marks);
        marks.retain(Mark::is_kept);
        for mark in &marks {
            mark.follow(changes, |at| self.pos(at));
        }
        self.vim.marks = marks;
        let operation = self.operation.get_or_insert_default();
        let (mut grown, mut shrunk) = (0, 0);
        for Change { range, added } in changes {
            let start = range.start + grown - shrunk;
            let first = operation
                .change_start
                .map_or(start, |first| first.min(start));
            operation.change_start = Some(first);
            operation.texts.push(added.clone());
            self.vim.last_edit_end = start + added.len();
            grown += added.len();
            shrunk += range.len();
        }
        operation.has_change = true;
        operation.listeners = operation.listeners.or(self.vim.listeners);
    }

    fn end_operation(&mut self) {
        let Some(operation) = &mut self.operation else {
            return;
        };
        let (is_vim, moved) = (operation.is_vim, operation.caret_moved);
        let texts = std::mem::take(&mut operation.texts);
        if operation.has_change {
            for _ in 0..operation.listeners.unwrap_or(0) {
                self.note_changes(&texts);
            }
        }
        if moved {
            self.caret_moved(is_vim);
        }
        self.operation = None;
        if moved && is_vim {
            self.editor.reveal(None);
        }
    }

    fn caret_moved(&mut self, is_vim: bool) {
        if self.vim.state.is_inserting {
            if self.shared.macros.is_playing {
                return;
            }
            if self.shared.macros.inserted.expects_move {
                self.shared.macros.inserted.expects_move = false;
            } else {
                self.shared.macros.starts_anew = true;
                self.vim.state.insert_end = Some(self.mark(self.head(), true));
            }
        } else if !is_vim {
            self.follow_selection();
        }
    }

    /// Something else than a key selected something, such as the mouse.
    pub fn follow_selection(&mut self) {
        let (mut anchor, mut head) = (self.anchor(), self.head());
        let is_selected = self.is_selected();
        let state = &self.vim.state;
        if state.is_visual && !is_selected {
            // The place that this remembers was in the text before, so nothing can go wrong.
            let _ = self.leave_visual(false);
        } else if !state.is_visual && !state.is_inserting && is_selected {
            self.vim.state.is_visual = true;
            self.vim.state.is_line = false;
            self.set_mode(Mode::Visual);
        }
        if self.vim.state.is_visual {
            if head < anchor {
                anchor.ch -= 1;
            } else {
                head.ch -= 1;
            }
            self.vim.state.sel = Sel::new(anchor, head);
            self.mark_selection(anchor, head);
        } else if !self.vim.state.is_inserting {
            self.vim.state.wanted_ch = self.head().ch;
        }
    }

    // Marks and modes.

    /// If it `goes_on`, it is after what is written there.
    pub fn mark(&mut self, pos: Pos, goes_on: bool) -> Mark {
        let at = self.index(pos);
        let mark = Mark::new(at, self.pos(at), goes_on);
        self.vim.marks.push(mark.clone());
        mark
    }

    pub fn set_mark(&mut self, name: char, pos: Pos) {
        if name == '<' || name == '>' || units::is_latin(name) {
            let mark = self.mark(pos, false);
            self.vim.state.marks.set(name, mark);
        }
    }

    pub fn mark_selection(&mut self, one: Pos, other: Pos) {
        self.set_mark('<', one.min(other));
        self.set_mark('>', one.max(other));
    }

    pub fn mark_pos(&mut self, name: char) -> Option<Pos> {
        match name {
            '\'' | '`' => {
                let caret = self.head();
                Some(self.shared.jumps.find(-1, caret).unwrap_or_default())
            }
            '.' => Some(self.pos(self.vim.last_edit_end)),
            _ => self.vim.state.marks.get(name)?.find(),
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.vim.mode = mode;
        self.vim.state.status.clear();
    }

    /// If the caret does not move, somebody else puts it where it belongs.
    pub fn leave_visual(&mut self, moves_caret: bool) -> Outcome<()> {
        if moves_caret {
            self.set_caret(self.clip(self.vim.state.sel.head, None));
        }
        self.remember_selection()?;
        let state = &mut self.vim.state;
        state.is_visual = false;
        state.is_line = false;
        state.is_block = false;
        if !state.is_inserting {
            self.set_mode(Mode::Normal);
        }
        Ok(())
    }

    pub fn remember_selection(&mut self) -> Outcome<()> {
        let Sel { anchor, mut head } = self.vim.state.sel;
        if let Some(pasted) = self
            .vim
            .state
            .last_pasted
            .clone()
            .filter(|text| !text.is_empty())
        {
            let (at, len) = (self.index(anchor) + pasted.len(), self.editor.text().len());
            if at > len {
                // JavaScript counts in UTF-16.
                let text = self.editor.text();
                let extra = |text: &str| text.len() - text.encode_utf16().count();
                let at = at - extra(&text[..self.index(anchor)]) - extra(&pasted);
                let len = len - extra(text);
                return Err(Fault(format!(
                    "RangeError: Invalid position {at} in document of length {len}"
                )));
            }
            head = self.pos(self.editor.text().floor_char_boundary(at));
            self.vim.state.last_pasted = None;
        }
        let State {
            is_line, is_block, ..
        } = self.vim.state;
        self.vim.state.last_selection = Some(LastSelection {
            anchor: self.mark(anchor, false),
            head: self.mark(head, false),
            is_line,
            is_block,
        });
        Ok(())
    }

    /// Forgets what was typed of a command.
    pub fn clear_input(&mut self) {
        self.vim.state.input = Rc::new(RefCell::new(Input::default()));
        self.vim.state.takes_literal = false;
        self.vim.state.status.clear();
        for _ in 0..self.vim.returning {
            if self.vim.state.is_visual {
                continue;
            }
            self.vim.returning -= 1;
            if std::mem::take(&mut self.vim.state.returns_to_insert) && !self.vim.state.is_inserting
            {
                self.insert_at(self.head());
            }
        }
    }

    /// Goes on after something that the original cannot do.
    pub fn start_over(&mut self) {
        let State {
            is_inserting,
            is_visual,
            ..
        } = self.vim.state;
        self.vim.lost.get_or_insert(Forgotten {
            is_inserting,
            is_visual,
        });
        self.vim.state = State::new();
    }

    pub fn note_jump(&mut self, from: Pos, to: Pos) {
        if from != to {
            let mut jumps = std::mem::take(&mut self.shared.jumps);
            jumps.add(from, to, |pos| self.mark(pos, false));
            self.shared.jumps = jumps;
        }
    }

    /// The list of what is inserted starts with nothing.
    pub fn forget_inserted(&mut self) {
        self.shared.macros.inserted = Inserted::default();
    }

    // Showing matches.

    pub fn highlight_soon(&mut self, pattern: &Rc<Pattern>) {
        let due = self.editor.now() + HIGHLIGHT_DELAY;
        self.shared.highlight = Some((due, self.vim.id, pattern.clone()));
        self.vim.state.has_searched = true;
    }

    pub fn highlight(&mut self, pattern: Rc<Pattern>) {
        let overlay = &self.vim.state.overlay;
        if overlay
            .as_ref()
            .is_some_and(|overlay| Rc::ptr_eq(overlay, &pattern))
        {
            return;
        }
        if overlay.is_some() {
            self.vim.shown = None;
        }
        if pattern.can_be_shown() {
            self.vim.shown = Some(pattern.clone());
        }
        self.vim.state.overlay = Some(pattern);
        self.vim.state.has_searched = true;
    }

    /// What is about to be shown is shown still. The original forgets to stop it.
    pub fn clear_highlight(&mut self) {
        self.vim.shown = None;
        self.vim.state.overlay = None;
        self.vim.state.has_searched = true;
    }

    // Handles of lines, for `:g`.

    pub fn line_handle(&mut self, line: i64) -> usize {
        self.vim.line_changes.get_or_insert_default();
        self.index(Pos::new(line, 0))
    }

    pub fn handled_line(&self, handle: usize) -> Option<i64> {
        let mut changes = self.vim.line_changes.as_ref()?.iter();
        let at = changes.try_fold(handle, |at, changes| moved(at, changes, true, Lost::After))?;
        let pos = self.pos(at.min(self.editor.text().len()));
        (pos.ch == 0).then_some(pos.line)
    }
}

/// CodeMirror keeps lines apart with line feeds only.
fn with_line_feeds(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// The main one of several ranges, after those that overlap became one.
fn main_of(mut ranges: Vec<Selected>, mut primary: usize) -> Option<Selected> {
    let touches = |before: &Selected, range: &Selected| {
        let (before, range) = (before.range(), range.range());
        if range.is_empty() {
            range.start <= before.end
        } else {
            range.start < before.end
        }
    };
    if !ranges.is_sorted_by_key(|range| range.range().start) {
        let main = *ranges.get(primary)?;
        ranges.sort_by_key(|range| range.range().start);
        primary = ranges.iter().position(|range| *range == main)?;
    }
    let mut at = 1;
    while at < ranges.len() {
        if touches(&ranges[at - 1], &ranges[at]) {
            let last = ranges.remove(at);
            let before = &mut ranges[at - 1];
            let (from, to) = (
                before.range().start,
                before.range().end.max(last.range().end),
            );
            *before = if last.anchor > last.head {
                Selected {
                    anchor: to,
                    head: from,
                }
            } else {
                Selected {
                    anchor: from,
                    head: to,
                }
            };
            if at <= primary {
                primary -= 1;
            }
        } else {
            at += 1;
        }
    }
    ranges.get(primary).copied()
}
