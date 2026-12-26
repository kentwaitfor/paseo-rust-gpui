//! A text while somebody writes in it: where the caret is, what an input method has not finished, and what can be
//! undone. What can be undone in one go is what CodeMirror takes back in one go.
//!
//! Its lines end with a line feed only.

use std::cmp::Ordering;
use std::mem;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use super::text::Text;

/// What is typed after a longer pause is undone on its own.
const PAUSE: Duration = Duration::from_millis(500);
/// So many steps are kept for sure. Once there are `SLACK` more, they are cut back to that and one more.
const MOST: usize = 100;
const SLACK: usize = 20;
/// So many selections are kept beside each step, and the last one.
const MOST_SELECTED: usize = 200;

/// Puts something else in the place of a part of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub added: String,
}

impl Change {
    pub fn new(range: Range<usize>, added: impl Into<String>) -> Self {
        Self {
            range,
            added: added.into(),
        }
    }
}

/// Which side of what is added a place goes to that was there before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Before,
    After,
}

/// Where a place is after the changes, which are in the order of the text and do not overlap.
pub fn moved(place: usize, changes: &[Change], side: Side) -> usize {
    let mut to = place;
    for Change { range, added } in changes {
        if place < range.start {
            break;
        }
        if place < range.end || range.start == range.end && place == range.end {
            let start = to - (place - range.start);
            let is_before = side == Side::Before || !range.is_empty() && place == range.start;
            return if is_before {
                start
            } else {
                start + added.len()
            };
        }
        to = to + added.len() - range.len();
    }
    to
}

/// What is selected, from where it began to where the caret is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub const fn at(place: usize) -> Self {
        Self {
            anchor: place,
            head: place,
        }
    }

    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub const fn is_empty(self) -> bool {
        self.anchor == self.head
    }

    /// Where it is after the changes. `side` is for a caret, because a selection does not grow.
    #[must_use]
    pub fn moved(self, changes: &[Change], side: Side) -> Self {
        let sides = match self.anchor.cmp(&self.head) {
            Ordering::Less => (Side::After, Side::Before),
            Ordering::Equal => (side, side),
            Ordering::Greater => (Side::Before, Side::After),
        };
        Self {
            anchor: moved(self.anchor, changes, sides.0),
            head: moved(self.head, changes, sides.1),
        }
    }
}

/// What a person did, which decides about what is undone with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Typing or deleting. It joins what was done just before next to it.
    Typing,
    /// An input method changed its mind.
    Composing,
    /// It belongs to what was done just before.
    Along,
    /// It belongs to the last change, whatever was done since.
    Always,
    Other,
}

/// Several changes at once, and what is selected then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// In the order of the text. They do not overlap.
    pub changes: Vec<Change>,
    pub selection: Selection,
    pub kind: Kind,
}

/// What became of the text, for those who keep something about its lines.
#[derive(Debug, Clone)]
pub struct Step {
    pub before: Arc<Text>,
    pub after: Arc<Text>,
    pub changes: Vec<Change>,
}

/// The lines from the first to the last change, before and after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lines {
    pub first: usize,
    /// Where they ended.
    pub before: usize,
    /// Where they end now.
    pub after: usize,
}

impl Step {
    pub fn lines(&self) -> Lines {
        let start = self.changes.first().map_or(0, |change| change.range.start);
        let end = self.changes.last().map_or(0, |change| change.range.end);
        let before = self.before.line_at(end) + 1;
        Lines {
            first: self.before.line_at(start),
            before,
            after: self.after.line_count() - (self.before.line_count() - before),
        }
    }
}

/// What a person selected something with. Selecting on and on with the same is one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Keys,
    Mouse,
    /// Going to what was looked for.
    Search,
    /// Each time is a step.
    Other,
}

#[derive(Debug)]
struct Done {
    /// What takes it back. Without it, something was only selected before the first change.
    back: Option<Back>,
    /// What was selected afterwards, one after the other, except for what is selected now.
    selected: Vec<Selection>,
}

#[derive(Debug)]
struct Back {
    changes: Vec<Change>,
    before: Selection,
}

/// What was done last, if it can go on.
#[derive(Debug, Clone, Copy)]
enum Last {
    Edit(Duration),
    Selection(Way, Duration),
}

#[derive(Debug)]
pub struct Buffer {
    text: Arc<Text>,
    selection: Selection,
    composing: Option<Range<usize>>,
    done: Vec<Done>,
    undone: Vec<Done>,
    last: Option<Last>,
    steps: Vec<Step>,
}

impl Buffer {
    pub fn new(text: Arc<Text>) -> Self {
        Self {
            text,
            selection: Selection::default(),
            composing: None,
            done: Vec::new(),
            undone: Vec::new(),
            last: None,
            steps: Vec::new(),
        }
    }

    /// Begins with something else selected.
    #[must_use]
    pub fn selecting(self, selection: Selection) -> Self {
        Self { selection, ..self }
    }

    pub fn text(&self) -> &Arc<Text> {
        &self.text
    }

    pub fn selection(&self) -> Selection {
        self.selection
    }

    /// What an input method writes at the moment.
    pub fn composing(&self) -> Option<Range<usize>> {
        self.composing.clone()
    }

    pub fn finish_composing(&mut self) {
        self.composing = None;
    }

    /// It is a step that can be taken back on its own, even if it was selected before.
    pub fn select(&mut self, selection: Selection) {
        self.select_by(Way::Other, selection, Duration::ZERO);
    }

    /// `now` only has to grow.
    pub fn select_by(&mut self, way: Way, selection: Selection, now: Duration) {
        let whole = self.text.whole();
        let selection = Selection {
            anchor: whole.floor_char_boundary(selection.anchor),
            head: whole.floor_char_boundary(selection.head),
        };
        self.composing = None;
        if !self.goes_on(way, now) {
            remember(&mut self.done, self.selection);
            self.last = Some(Last::Selection(way, now));
        }
        self.selection = selection;
    }

    /// Whether selecting goes on, so that one can only go back to where it began.
    fn goes_on(&self, way: Way, now: Duration) -> bool {
        let before = self.done.last().and_then(|done| done.selected.last());
        let is_like = |before: &Selection| before.is_empty() == self.selection.is_empty();
        way != Way::Other
            && before.is_some_and(is_like)
            && matches!(self.last, Some(Last::Selection(last, at)) if last == way && now - at < PAUSE)
    }

    /// What changed since the last time.
    pub fn take_steps(&mut self) -> Vec<Step> {
        mem::take(&mut self.steps)
    }

    /// `now` only has to grow.
    pub fn edit(&mut self, edit: Edit, now: Duration) {
        let Edit {
            changes,
            selection,
            kind,
        } = edit;
        self.composing = None;
        if changes.is_empty() {
            self.select(selection);
            return;
        }
        let before = self.selection;
        let last = match self.last {
            Some(Last::Edit(at)) => Some(at),
            _ => None,
        };
        let joins = match kind {
            Kind::Typing => {
                last.is_some_and(|last| now - last < PAUSE) && self.is_next_to(&changes)
            }
            Kind::Composing | Kind::Along => last.is_some(),
            Kind::Always => true,
            Kind::Other => false,
        };
        let len = self.text.whole().len();
        let back = self.change(changes);
        self.selection = selection;
        self.undone.clear();
        self.last = Some(Last::Edit(now));
        let joined = self.done.last_mut().filter(|_| joins);
        match joined.and_then(|done| Some((done.back.as_mut()?, &mut done.selected))) {
            Some((done, selected)) => {
                let after = self.text.whole().len();
                done.changes = composed(&back, &done.changes, after, len);
                selected.clear();
            }
            None => {
                let changes = back;
                add(&mut self.done, Back { changes, before });
            }
        }
    }

    /// Writes this in place of a part, or else of what is not finished or selected.
    pub fn write(&mut self, range: Option<Range<usize>>, text: &str, kind: Kind, now: Duration) {
        let range = self.meant(range);
        let end = range.start + text.len();
        let edit = Edit {
            changes: vec![Change::new(range, text)],
            selection: Selection::at(end),
            kind,
        };
        self.edit(edit, now);
    }

    /// Writes what an input method has not finished yet. `selected` counts from its start.
    pub fn compose(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        now: Duration,
    ) {
        let kind = if self.composing.is_some() {
            Kind::Composing
        } else {
            Kind::Typing
        };
        let start = self.meant(range.clone()).start;
        self.write(range, text, kind, now);
        self.composing = (!text.is_empty()).then(|| start..start + text.len());
        if let Some(selected) = selected {
            let within = |place: usize| start + text.floor_char_boundary(place);
            self.selection = Selection {
                anchor: within(selected.start),
                head: within(selected.end),
            };
        }
    }

    /// Takes back the last change, and what was selected since. Tells whether there was one.
    pub fn undo(&mut self) -> bool {
        mem::swap(&mut self.done, &mut self.undone);
        let was_done = self.redo();
        mem::swap(&mut self.done, &mut self.undone);
        was_done
    }

    pub fn redo(&mut self) -> bool {
        let Some(last) = self.undone.pop_if(|last| last.back.is_some()) else {
            return false;
        };
        let Some(Back { changes, before }) = last.back else {
            return false;
        };
        let now = self.selection;
        let changes = self.change(changes);
        self.go_back_to(before);
        if changes.is_empty() {
            remember(&mut self.done, now);
            return true;
        }
        let selected = last.selected.first().copied();
        let back = Back {
            before: selected.unwrap_or_else(|| before.moved(&changes, Side::After)),
            changes,
        };
        add(&mut self.done, back);
        true
    }

    /// Selects again what was selected before, or takes back the change that was after that.
    pub fn undo_selection(&mut self) -> bool {
        mem::swap(&mut self.done, &mut self.undone);
        let was_done = self.redo_selection();
        mem::swap(&mut self.done, &mut self.undone);
        was_done
    }

    pub fn redo_selection(&mut self) -> bool {
        let last = self.undone.last_mut();
        let Some(before) = last.and_then(|last| last.selected.pop()) else {
            return self.redo();
        };
        remember(&mut self.done, self.selection);
        self.go_back_to(before);
        true
    }

    fn go_back_to(&mut self, selection: Selection) {
        self.composing = None;
        self.selection = selection;
        self.last = None;
    }

    fn meant(&self, range: Option<Range<usize>>) -> Range<usize> {
        let range = range
            .or_else(|| self.composing.clone())
            .unwrap_or_else(|| self.selection.range());
        let whole = self.text.whole();
        let start = whole.floor_char_boundary(range.start);
        start..whole.floor_char_boundary(range.end).max(start)
    }

    fn is_next_to(&self, changes: &[Change]) -> bool {
        let back = self.done.last().and_then(|done| done.back.as_ref());
        back.is_some_and(|back| {
            // These are the places after the last changes.
            let touches = |change: &Change| {
                let meets = |other: &Change| {
                    change.range.end >= other.range.start && change.range.start <= other.range.end
                };
                back.changes.iter().any(meets)
            };
            changes.iter().any(touches)
        })
    }

    /// Gives what takes it back.
    fn change(&mut self, changes: Vec<Change>) -> Vec<Change> {
        let whole = self.text.whole();
        let added: usize = changes.iter().map(|change| change.added.len()).sum();
        let (mut text, mut back) = (String::with_capacity(whole.len() + added), Vec::new());
        let mut end = 0;
        for Change { range, added } in &changes {
            text.push_str(&whole[end..range.start]);
            let start = text.len();
            text.push_str(added);
            back.push(Change::new(start..text.len(), &whole[range.clone()]));
            end = range.end;
        }
        text.push_str(&whole[end..]);
        let after = Arc::new(Text::new(text.into()));
        let before = mem::replace(&mut self.text, after.clone());
        self.steps.push(Step {
            before,
            after,
            changes,
        });
        back
    }
}

/// Keeps what was selected before something else is.
fn remember(steps: &mut Vec<Done>, selection: Selection) {
    if steps.is_empty() {
        steps.push(Done {
            back: None,
            selected: vec![],
        });
    }
    let Some(Done { selected, .. }) = steps.last_mut() else {
        return;
    };
    if selected.last() != Some(&selection) {
        selected.drain(..selected.len().saturating_sub(MOST_SELECTED));
        selected.push(selection);
    }
}

fn add(steps: &mut Vec<Done>, back: Back) {
    if steps.len() >= MOST + SLACK {
        steps.drain(..steps.len() - MOST - 1);
    }
    steps.push(Done {
        back: Some(back),
        selected: vec![],
    });
}

/// A part of a text that stays, or that something else is put in the place of.
#[derive(Debug, Clone)]
struct Part {
    len: usize,
    added: Option<String>,
}

/// The parts of a text, the first one last.
fn parts(changes: &[Change], len: usize) -> Vec<Part> {
    let (mut parts, mut end) = (Vec::new(), 0);
    let kept = |len| Part { len, added: None };
    for Change { range, added } in changes {
        if end < range.start {
            parts.push(kept(range.start - end));
        }
        parts.push(Part {
            len: range.len(),
            added: Some(added.clone()),
        });
        end = range.end;
    }
    if end < len {
        parts.push(kept(len - end));
    }
    parts.reverse();
    parts
}

fn push(parts: &mut Vec<Part>, part: Part, joins: bool) {
    let is_nothing = part.added.as_ref().is_none_or(String::is_empty);
    if part.len == 0 && is_nothing {
        return;
    }
    if let Some(last) = parts.last_mut() {
        let last_adds = last.added.as_ref().is_some_and(|added| !added.is_empty());
        let is_alike = is_nothing && !last_adds && last.added.is_some() == part.added.is_some();
        if is_alike || part.len == 0 && last.len == 0 || joins {
            last.len += part.len;
            if let (Some(last), Some(added)) = (&mut last.added, part.added) {
                last.push_str(&added);
            }
            return;
        }
    }
    parts.push(part);
}

/// Two sets of changes as one, the way CodeMirror does it. The numbers are how long the text is before each of them.
fn composed(first: &[Change], second: &[Change], before: usize, between: usize) -> Vec<Change> {
    let (mut first, mut second) = (parts(first, before), parts(second, between));
    let mut all = Vec::new();
    let mut is_open = false;
    loop {
        // Something deleted before, and something added now, have nothing on the other side.
        let gone = first.pop_if(|a| a.added.as_deref() == Some(""));
        if let Some(part) = gone.or_else(|| second.pop_if(|b| b.len == 0)) {
            push(&mut all, part, is_open);
            continue;
        }
        let (Some(a), Some(b)) = (first.last_mut(), second.last_mut()) else {
            break;
        };
        let a_len = a.added.as_ref().map_or(a.len, String::len);
        let len = a_len.min(b.len);
        let (a_goes_on, b_goes_on) = (a_len > len, b.len > len);
        let known = all.len();
        // What is left of them later has nothing of this any more.
        let part = match (&mut a.added, &mut b.added) {
            (None, None) => Part { len, added: None },
            (None, Some(added)) => Part {
                len,
                added: Some(mem::take(added)),
            },
            (Some(text), None) => {
                let rest = text.split_off(len);
                Part {
                    len: mem::take(&mut a.len),
                    added: Some(mem::replace(text, rest)),
                }
            }
            (Some(text), Some(added)) => {
                text.drain(..len);
                Part {
                    len: mem::take(&mut a.len),
                    added: Some(mem::take(added)),
                }
            }
        };
        let changes = a.added.is_some() && a_goes_on || b.added.is_some() && b_goes_on;
        push(&mut all, part, is_open);
        is_open = changes && (is_open || all.len() > known);
        if a.added.is_none() {
            a.len -= len;
        }
        b.len -= len;
        if !a_goes_on {
            first.pop();
        }
        if !b_goes_on {
            second.pop();
        }
    }
    let mut at = 0;
    let change = |Part { len, added }| {
        let start = at;
        at += len;
        added.map(|added| Change::new(start..at, added))
    };
    all.into_iter().filter_map(change).collect()
}
