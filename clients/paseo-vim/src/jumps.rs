//! Where the caret was before it went far away.

use crate::places::{Mark, Pos};

const SIZE: i64 = 100;

#[derive(Debug)]
pub struct Jumps {
    at: i64,
    head: i64,
    tail: i64,
    marks: Vec<Option<Mark>>,
    /// Where the caret was before `*` or `#` went to the start of the word.
    pub before_word: Option<Pos>,
}

impl Default for Jumps {
    fn default() -> Self {
        Self {
            at: -1,
            head: 0,
            tail: 0,
            marks: vec![None; SIZE as usize],
            before_word: None,
        }
    }
}

impl Jumps {
    fn mark(&self, at: i64) -> Option<&Mark> {
        let at = (SIZE + at) % SIZE;
        usize::try_from(at)
            .ok()
            .and_then(|at| self.marks.get(at))?
            .as_ref()
    }

    pub fn add(&mut self, from: Pos, to: Pos, mut mark: impl FnMut(Pos) -> Mark) {
        let last = if self.at < 0 {
            None
        } else {
            self.mark(self.at)
        };
        // A place that is written down already is not written down again.
        let is_new = last.is_none_or(|last| last.find().is_some_and(|last| last != from));
        for pos in [from].into_iter().filter(|_| is_new).chain([to]) {
            self.at += 1;
            self.marks[(self.at % SIZE) as usize] = Some(mark(pos));
        }
        self.head = self.at;
        self.tail = (self.at - SIZE + 1).max(0);
    }

    pub fn go(&mut self, offset: i64, caret: Pos) -> Option<Mark> {
        // The upper end counts first, as in the original.
        self.at = (self.at + offset).max(self.tail).min(self.head);
        let mut mark = self.mark(self.at);
        if mark.is_some_and(|mark| mark.find().is_none()) {
            let step = if offset > 0 { 1 } else { -1 };
            loop {
                self.at += step;
                mark = self.mark(self.at);
                let is_elsewhere = |mark: &Mark| mark.find().is_some_and(|pos| pos != caret);
                if mark.is_some_and(is_elsewhere) || self.at >= self.head || self.at <= self.tail {
                    break;
                }
            }
        }
        mark.cloned()
    }

    pub fn find(&mut self, offset: i64, caret: Pos) -> Option<Pos> {
        let at = self.at;
        let mark = self.go(offset, caret);
        self.at = at;
        mark?.find()
    }
}
