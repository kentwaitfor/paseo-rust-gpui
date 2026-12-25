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
/// More steps than these are not kept.
const MOST: usize = 100;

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

#[derive(Debug)]
struct Done {
    /// One after the other, each with what takes it back.
    steps: Vec<(Vec<Change>, Vec<Change>)>,
    before: Selection,
    after: Selection,
}

#[derive(Debug)]
pub struct Buffer {
    text: Arc<Text>,
    selection: Selection,
    composing: Option<Range<usize>>,
    done: Vec<Done>,
    undone: Vec<Done>,
    /// When something was typed, if nothing else happened since.
    last: Option<Duration>,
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

    pub fn select(&mut self, selection: Selection) {
        let whole = self.text.whole();
        let selection = Selection {
            anchor: whole.floor_char_boundary(selection.anchor),
            head: whole.floor_char_boundary(selection.head),
        };
        self.composing = None;
        if self.selection != selection {
            self.selection = selection;
            self.last = None;
        }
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
        let joins = match kind {
            Kind::Typing => {
                self.last.is_some_and(|last| now - last < PAUSE) && self.is_next_to(&changes)
            }
            Kind::Composing | Kind::Along => self.last.is_some(),
            Kind::Other => false,
        };
        let back = self.change(changes.clone());
        self.selection = selection;
        self.undone.clear();
        self.last = Some(now);
        match self.done.last_mut().filter(|_| joins) {
            Some(done) => {
                done.steps.push((changes, back));
                done.after = selection;
            }
            None => self.done.push(Done {
                steps: vec![(changes, back)],
                before,
                after: selection,
            }),
        }
        if self.done.len() > MOST {
            self.done.remove(0);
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

    pub fn undo(&mut self) -> bool {
        let Some(done) = self.done.pop() else {
            return false;
        };
        for (_, back) in done.steps.iter().rev() {
            self.change(back.clone());
        }
        self.jump(done.before);
        self.undone.push(done);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(done) = self.undone.pop() else {
            return false;
        };
        for (changes, _) in &done.steps {
            self.change(changes.clone());
        }
        self.jump(done.after);
        self.done.push(done);
        true
    }

    fn jump(&mut self, selection: Selection) {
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
        let last = self.done.last().and_then(|done| done.steps.last());
        last.is_some_and(|(_, back)| {
            // These are the places after the last changes.
            let touches = |change: &Change| {
                let meets = |other: &Change| {
                    change.range.end >= other.range.start && change.range.start <= other.range.end
                };
                back.iter().any(meets)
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
