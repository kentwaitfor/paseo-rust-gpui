//! Which entries show only their first line.

use std::collections::HashMap;

use crate::entry::{Entry, Thread};
use crate::request::Number;

/// What a person folded and unfolded, in every pull request that was here.
#[derive(Debug, Clone, Default)]
pub struct Folds(HashMap<(Number, String), bool>);

impl Folds {
    fn get(&self, request: Number, id: &str, at_first: bool) -> bool {
        let chosen = self.0.get(&(request, id.to_owned()));
        chosen.copied().unwrap_or(at_first)
    }

    pub fn is_folded(&self, request: Number, entry: &Entry) -> bool {
        self.get(request, entry.id(), entry.is_folded_at_first())
    }

    /// Also one that is under a review.
    pub fn is_thread_folded(&self, request: Number, thread: &Thread) -> bool {
        self.get(request, &thread.id, thread.is_folded_at_first())
    }

    pub fn set(&mut self, request: Number, id: &str, is_folded: bool) {
        self.0.insert((request, id.to_owned()), is_folded);
    }
}
