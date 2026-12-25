//! The text of a field while somebody writes in it: where the caret is, what is selected, what an
//! input method has not finished yet, and what can be undone.
//!
//! Places are bytes from the start. What the system asks about is counted in UTF-16, see [`utf16`].

use std::mem;
use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// How far a key goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// What a person sees as one character.
    Letter,
    Word,
    /// To the edge of the text between two line breaks, and no further.
    Line,
    /// The same, but from an edge to the next one.
    Paragraph,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    Back,
    Ahead,
}

/// Where the user is. They differ while something is selected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Selection {
    /// Where selecting began.
    anchor: usize,
    /// Where the caret is.
    caret: usize,
}

struct Change {
    at: usize,
    removed: String,
    added: String,
}

/// What one undo takes back.
struct Group {
    before: Selection,
    after: Selection,
    changes: Vec<Change>,
}

/// It has no `Debug`, so that a password can't get into a log.
#[derive(Default)]
pub(super) struct Edited {
    text: String,
    selection: Selection,
    /// What an input method writes at the moment. The user still chooses how it is spelled.
    composing: Option<Range<usize>>,
    done: Vec<Group>,
    undone: Vec<Group>,
    /// What is typed now belongs to the last group.
    is_typing: bool,
}

impl Edited {
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn selected(&self) -> Range<usize> {
        let Selection { anchor, caret } = self.selection;
        anchor.min(caret)..anchor.max(caret)
    }

    pub(super) fn caret(&self) -> usize {
        self.selection.caret
    }

    pub(super) fn is_reversed(&self) -> bool {
        self.selection.caret < self.selection.anchor
    }

    pub(super) fn composing(&self) -> Option<Range<usize>> {
        self.composing.clone()
    }

    /// Starts anew with this text. There is nothing to undo then.
    pub(super) fn set(&mut self, text: String) {
        let end = text.len();
        *self = Self {
            text,
            ..Self::default()
        };
        self.go(end);
    }

    pub(super) fn go(&mut self, to: usize) {
        self.select(to, to);
    }

    /// Moves the caret, and leaves the other end of the selection where it is.
    pub(super) fn extend(&mut self, to: usize) {
        self.select(self.selection.anchor, to);
    }

    pub(super) fn select(&mut self, anchor: usize, caret: usize) {
        self.selection = Selection {
            anchor: self.text.floor_char_boundary(anchor),
            caret: self.text.floor_char_boundary(caret),
        };
        self.composing = None;
        self.is_typing = false;
    }

    /// Where a step from the caret ends.
    pub(super) fn beside(&self, step: Step, direction: Direction) -> usize {
        let from = self.caret();
        let text = &self.text;
        match (step, direction) {
            (Step::Letter, Direction::Back) => {
                let mut cursor = GraphemeCursor::new(from, text.len(), true);
                cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0)
            }
            (Step::Letter, Direction::Ahead) => {
                let mut cursor = GraphemeCursor::new(from, text.len(), true);
                let next = cursor.next_boundary(text, 0).ok().flatten();
                next.unwrap_or(text.len())
            }
            (Step::Word, Direction::Back) => {
                let mut words = text[..from].unicode_word_indices();
                words.next_back().map_or(0, |(start, _)| start)
            }
            (Step::Word, Direction::Ahead) => {
                let mut words = text[from..].unicode_word_indices();
                let end = |(start, word): (usize, &str)| from + start + word.len();
                words.next().map_or(text.len(), end)
            }
            (Step::Line, Direction::Back) => line_around(text, from).start,
            (Step::Line, Direction::Ahead) => line_around(text, from).end,
            (Step::Paragraph, Direction::Back) => {
                line_around(text, self.beside(Step::Letter, Direction::Back)).start
            }
            (Step::Paragraph, Direction::Ahead) => {
                line_around(text, self.beside(Step::Letter, Direction::Ahead)).end
            }
            (Step::All, Direction::Back) => 0,
            (Step::All, Direction::Ahead) => text.len(),
        }
    }

    /// The word at a place, or what is between two words there.
    pub(super) fn word_at(&self, at: usize) -> Range<usize> {
        let line = line_around(&self.text, at);
        let mut parts = self.text[line.clone()].split_word_bound_indices();
        let ends_after = |(start, part): &(usize, &str)| line.start + start + part.len() > at;
        match parts.find(ends_after) {
            Some((start, part)) => line.start + start..line.start + start + part.len(),
            // After the last word of a line it is that one.
            None => {
                let last = self.text[line.clone()]
                    .split_word_bound_indices()
                    .next_back();
                last.map_or(line.clone(), |(start, _)| line.start + start..line.end)
            }
        }
    }

    /// The text between two line breaks.
    pub(super) fn line_at(&self, at: usize) -> Range<usize> {
        line_around(&self.text, at)
    }

    /// Writes this in place of what is selected or not finished, as typing does. Undoing takes back
    /// all that was typed without a pause to move or select.
    pub(super) fn type_text(&mut self, range: Option<Range<usize>>, text: &str) {
        let range = self.meant(range);
        self.group();
        self.replace(range.clone(), text);
        self.end_at(range.start + text.len());
        self.composing = None;
    }

    /// Writes what is not finished yet. `selected` counts from its start.
    pub(super) fn compose(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
    ) {
        let range = self.meant(range);
        self.group();
        self.replace(range.clone(), text);
        let start = range.start;
        self.composing = (!text.is_empty()).then(|| start..start + text.len());
        let selected = selected.unwrap_or(text.len()..text.len());
        let within = |place: usize| start + text.floor_char_boundary(place);
        self.selection = Selection {
            anchor: within(selected.start),
            caret: within(selected.end),
        };
        self.end_group();
    }

    /// Leaves what is not finished as it is.
    pub(super) fn finish_composing(&mut self) {
        self.composing = None;
    }

    /// Writes this in one go, as pasting does. It is undone by itself.
    pub(super) fn put(&mut self, range: Option<Range<usize>>, text: &str) {
        self.is_typing = false;
        self.type_text(range, text);
        self.is_typing = false;
    }

    /// Deletes what is selected, or else up to `to`. False if there is nothing.
    pub(super) fn delete(&mut self, to: usize) -> bool {
        let selected = self.selected();
        let range = if selected.is_empty() {
            self.caret().min(to)..self.caret().max(to)
        } else {
            selected
        };
        if range.is_empty() {
            return false;
        }
        self.type_text(Some(range), "");
        true
    }

    pub(super) fn undo(&mut self) -> bool {
        let Some(group) = self.done.pop() else {
            return false;
        };
        for change in group.changes.iter().rev() {
            let end = change.at + change.added.len();
            self.text.replace_range(change.at..end, &change.removed);
        }
        self.select(group.before.anchor, group.before.caret);
        self.undone.push(group);
        true
    }

    pub(super) fn redo(&mut self) -> bool {
        let Some(group) = self.undone.pop() else {
            return false;
        };
        for change in &group.changes {
            let end = change.at + change.removed.len();
            self.text.replace_range(change.at..end, &change.added);
        }
        self.select(group.after.anchor, group.after.caret);
        self.done.push(group);
        true
    }

    /// The system may leave out which text it means.
    pub(super) fn meant(&self, range: Option<Range<usize>>) -> Range<usize> {
        let range = range
            .or_else(|| self.composing.clone())
            .unwrap_or_else(|| self.selected());
        let start = self.text.floor_char_boundary(range.start);
        start..self.text.floor_char_boundary(range.end).max(start)
    }

    fn group(&mut self) {
        self.undone.clear();
        if !mem::replace(&mut self.is_typing, true) {
            self.done.push(Group {
                before: self.selection,
                after: self.selection,
                changes: Vec::new(),
            });
        }
    }

    fn replace(&mut self, range: Range<usize>, text: &str) {
        let change = Change {
            at: range.start,
            removed: self.text[range.clone()].to_owned(),
            added: text.to_owned(),
        };
        self.text.replace_range(range, text);
        if let Some(group) = self.done.last_mut() {
            group.changes.push(change);
        }
    }

    fn end_at(&mut self, place: usize) {
        self.selection = Selection {
            anchor: place,
            caret: place,
        };
        self.end_group();
    }

    fn end_group(&mut self) {
        if let Some(group) = self.done.last_mut() {
            group.after = self.selection;
        }
    }
}

fn line_around(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |before| before + 1);
    let end = text[at..].find('\n').map_or(text.len(), |after| at + after);
    start..end
}

/// Places as macOS, iOS and browsers count them.
pub(super) mod utf16 {
    use std::ops::Range;

    pub(in super::super) fn from(text: &str, place: usize) -> usize {
        text[..place].chars().map(char::len_utf16).sum()
    }

    /// One in the middle of a character counts as its start.
    pub(in super::super) fn to(text: &str, place: usize) -> usize {
        let mut passed = 0;
        for (start, letter) in text.char_indices() {
            passed += letter.len_utf16();
            if passed > place {
                return start;
            }
        }
        text.len()
    }

    pub(in super::super) fn range_from(text: &str, range: &Range<usize>) -> Range<usize> {
        from(text, range.start)..from(text, range.end)
    }

    pub(in super::super) fn range_to(text: &str, range: &Range<usize>) -> Range<usize> {
        to(text, range.start)..to(text, range.end)
    }
}

#[cfg(test)]
mod tests {
    use super::Direction::{Ahead, Back};
    use super::*;

    /// `|` is the caret, and `[` where selecting began.
    fn field(shown: &str) -> Edited {
        let mut edited = Edited::default();
        let plain = shown.replace(['|', '['], "");
        let place = |mark: char, other: char| {
            let at = shown.find(mark)?;
            Some(at - shown[..at].matches(other).count())
        };
        let caret = place('|', '[').expect("a caret");
        edited.set(plain);
        edited.select(place('[', '|').unwrap_or(caret), caret);
        edited
    }

    fn shown(edited: &Edited) -> String {
        let mut text = edited.text.clone();
        let Selection { anchor, caret } = edited.selection;
        if anchor == caret {
            text.insert(caret, '|');
        } else if anchor < caret {
            text.insert(caret, '|');
            text.insert(anchor, '[');
        } else {
            text.insert(anchor, '[');
            text.insert(caret, '|');
        }
        text
    }

    #[test]
    fn a_step_ends_where_a_browser_ends_it() {
        for (from, step, direction, to) in [
            ("ab|c", Step::Letter, Back, "a|bc"),
            ("|abc", Step::Letter, Back, "|abc"),
            ("a|👩‍👧b", Step::Letter, Ahead, "a👩‍👧|b"),
            ("ae\u{301}|", Step::Letter, Back, "a|e\u{301}"),
            ("one, two|", Step::Word, Back, "one, |two"),
            ("one, |two", Step::Word, Back, "|one, two"),
            ("one|, two three", Step::Word, Ahead, "one, two| three"),
            ("one |  ", Step::Word, Ahead, "one   |"),
            ("a\nb|c\nd", Step::Line, Back, "a\n|bc\nd"),
            ("a\n|bc\nd", Step::Line, Back, "a\n|bc\nd"),
            ("a\nb|c\nd", Step::Line, Ahead, "a\nbc|\nd"),
            ("a\n|bc\nd", Step::Paragraph, Back, "|a\nbc\nd"),
            ("a\nbc|\nd", Step::Paragraph, Ahead, "a\nbc\nd|"),
            ("a\nb|c", Step::All, Back, "|a\nbc"),
            ("a\nb|c", Step::All, Ahead, "a\nbc|"),
        ] {
            let mut edited = field(from);
            edited.go(edited.beside(step, direction));
            assert_eq!(shown(&edited), to, "{step:?} {direction:?} from {from}");
        }
    }

    #[test]
    fn a_double_click_takes_a_word_or_what_is_between_two() {
        let edited = field("|one, two\n\nthree");
        assert_eq!(edited.word_at(1), 0..3);
        assert_eq!(edited.word_at(3), 3..4);
        assert_eq!(edited.word_at(8), 5..8, "at the end of a line");
        assert_eq!(edited.word_at(9), 9..9, "in an empty one");
        assert_eq!(edited.word_at(15), 10..15);
        assert_eq!(edited.line_at(6), 0..8);
    }

    #[test]
    fn typing_replaces_what_is_selected() {
        let mut edited = field("a[bc|d");
        edited.type_text(None, "x");
        edited.type_text(None, "é");
        assert_eq!(shown(&edited), "axé|d");
        assert!(edited.delete(edited.beside(Step::Letter, Back)));
        assert_eq!(shown(&edited), "ax|d");
        assert!(!field("|a").delete(0), "there is nothing before it");
        let mut edited = field("a|bc[d");
        assert!(edited.is_reversed());
        edited.delete(0);
        assert_eq!(shown(&edited), "a|d");
    }

    #[test]
    fn undo_takes_back_what_was_typed_in_one_go() {
        let mut edited = field("|");
        for letter in ["o", "n", "e"] {
            edited.type_text(None, letter);
        }
        edited.delete(2);
        edited.put(None, " two");
        edited.type_text(None, "!");
        edited.go(0);
        edited.type_text(None, "¡");
        let mut seen = vec![shown(&edited)];
        while edited.undo() {
            seen.push(shown(&edited));
        }
        assert_eq!(seen, ["¡|on two!", "|on two!", "on two|", "on|", "|"]);
        while edited.redo() {}
        assert_eq!(shown(&edited), "¡|on two!");
        edited.undo();
        edited.type_text(None, "?");
        assert!(!edited.redo(), "something else was typed");
    }

    #[test]
    fn an_input_method_changes_its_mind_until_it_is_done() {
        let mut edited = field("[x|。");
        edited.compose(None, "に", None);
        edited.compose(None, "にほん", None);
        assert_eq!(edited.composing(), Some(0..9));
        // It converts the first part and shows which one that is.
        edited.compose(None, "日本語", Some(0..6));
        assert_eq!(shown(&edited), "[日本|語。");
        edited.type_text(None, "日本");
        assert_eq!(
            (shown(&edited), edited.composing()),
            ("日本|。".into(), None)
        );
        edited.undo();
        assert_eq!(shown(&edited), "[x|。");
    }

    #[test]
    fn an_input_method_can_give_up_or_reach_back() {
        let mut edited = field("a|");
        edited.compose(None, "か", None);
        edited.compose(None, "", None);
        assert_eq!((shown(&edited), edited.composing()), ("a|".into(), None));
        // A phone corrects a word that is finished already.
        let mut edited = field("teh |");
        edited.type_text(Some(0..3), "the");
        assert_eq!(shown(&edited), "the| ");
    }

    #[test]
    fn places_are_counted_in_utf_16_for_the_system() {
        let text = "a😀é";
        assert_eq!(utf16::range_from(text, &(1..5)), 1..3);
        assert_eq!(utf16::range_to(text, &(1..3)), 1..5);
        assert_eq!(utf16::to(text, 2), 1, "in the middle of the face");
        assert_eq!(utf16::to(text, 99), text.len());
    }
}
