//! When Codex makes a conversation shorter. Some versions tell it as an item, some with an older
//! message, and some in both ways, or without the end.

use std::collections::HashSet;

use indexmap::IndexSet;
use paseo_core::timeline::Item;

use super::texts::compaction_for;

#[derive(Default)]
pub struct Compactions {
    /// How often the user asked for it and Codex did not begin yet.
    asked: usize,
    /// The items that go on.
    running: IndexSet<String>,
    /// Those that the user asked for.
    by_user: HashSet<String>,
    /// How many ends came as an item whose older message did not come yet.
    ended_as_item: usize,
    /// How many ends came as the older message without their item.
    ended_as_news: usize,
}

impl Compactions {
    /// The user asked for it, or Codex refused that.
    pub fn ask(&mut self, asked: bool) {
        self.asked = match asked {
            true => self.asked + 1,
            false => self.asked.saturating_sub(1),
        };
    }

    /// The first one that begins after the user asked is the user's.
    fn is_by_user(&mut self) -> bool {
        let is_by_user = self.asked > 0;
        self.asked = self.asked.saturating_sub(1);
        is_by_user
    }

    pub fn started(&mut self, item: &str) -> Item {
        self.running.insert(item.into());
        let by_user = self.by_user.contains(item) || self.is_by_user();
        if by_user {
            self.by_user.insert(item.into());
        }
        compaction_for(true, by_user)
    }

    fn done(&mut self, item: Option<&str>) -> Item {
        let by_user = item.is_some_and(|item| self.by_user.remove(item)) || self.is_by_user();
        compaction_for(false, by_user)
    }

    /// The row for the end of an item, unless the conversation shows it.
    pub fn ended(&mut self, item: &str) -> Option<Item> {
        let is_late = !self.running.shift_remove(item) && !self.running.is_empty();
        if is_late {
            return None;
        }
        if self.ended_as_news > 0 {
            self.ended_as_news -= 1;
            return None;
        }
        self.ended_as_item += 1;
        Some(self.done(Some(item)))
    }

    /// The row for the older message, unless the conversation shows it. It names no item.
    pub fn news(&mut self) -> Option<Item> {
        if self.ended_as_item > 0 {
            self.ended_as_item -= 1;
            return None;
        }
        self.ended_as_news += 1;
        let oldest = self.running.shift_remove_index(0);
        Some(self.done(oldest.as_deref()))
    }

    /// Ends what goes on, because the turn is over.
    pub fn end_all(&mut self) -> Vec<Item> {
        let running = std::mem::take(&mut self.running);
        let ended = running.iter().map(|item| self.done(Some(item))).collect();
        self.forget();
        ended
    }

    /// Another turn begins, or the program is gone. What the user asked for can still come.
    pub fn forget(&mut self) {
        *self = Self {
            asked: self.asked,
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_that_comes_in_both_ways_shows_once() {
        let done = Some(compaction_for(false, false));
        let mut it = Compactions::default();
        it.started("a");
        assert_eq!(it.ended("a"), done);
        assert_eq!(it.news(), None);
        it.started("b");
        assert_eq!(it.news(), done);
        assert_eq!(it.ended("b"), None);
        // Without an item the message is all there is.
        assert_eq!(it.news(), done);
        assert!(it.end_all().is_empty());
        assert_eq!(it.news(), done);
    }

    #[test]
    fn an_item_that_ended_does_not_end_another_one() {
        let mut it = Compactions::default();
        it.started("a");
        it.started("b");
        assert!(it.news().is_some());
        assert_eq!(it.ended("a"), None);
        assert_eq!(it.end_all().len(), 1);
    }

    #[test]
    fn only_the_first_one_after_the_users_wish_is_theirs() {
        let mut it = Compactions::default();
        it.ask(true);
        it.ask(true);
        it.ask(false);
        assert_eq!(it.started("a"), compaction_for(true, true));
        assert_eq!(it.started("b"), compaction_for(true, false));
        assert_eq!(it.ended("a"), Some(compaction_for(false, true)));
        // Some versions of Codex do not end the last one.
        assert_eq!(it.end_all(), [compaction_for(false, false)]);
        it.ask(true);
        assert_eq!(it.news(), Some(compaction_for(false, true)));
    }
}
