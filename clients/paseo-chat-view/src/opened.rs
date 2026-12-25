//! What a person has opened in a chat.

use std::collections::HashSet;

/// Something that opens and closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fold {
    /// All that an agent did in a turn, by the prompt above it.
    Turn(String),
    /// Several tool calls, by the first of them.
    Group(String),
    Call {
        id: String,
        /// It has a row of its own.
        is_alone: bool,
    },
    /// Anything else that has a row, such as a task list.
    Row(String),
}

#[derive(Debug, Default)]
pub(crate) struct Opened {
    pub(crate) turns: HashSet<String>,
    /// Turns that ended while one of their calls was open. They don't fold.
    pub(crate) kept: HashSet<String>,
    groups: HashSet<String>,
    calls: HashSet<String>,
    rows: HashSet<String>,
}

fn set(all: &mut HashSet<String>, id: String, is_open: bool) {
    if is_open {
        all.insert(id);
    } else {
        all.remove(&id);
    }
}

impl Opened {
    pub(crate) fn has(&self, fold: &Fold) -> bool {
        match fold {
            Fold::Turn(id) => self.turns.contains(id),
            Fold::Group(id) => self.groups.contains(id),
            Fold::Call { id, .. } => self.calls.contains(id),
            Fold::Row(id) => self.rows.contains(id),
        }
    }

    pub(crate) fn toggle(&mut self, fold: Fold) {
        let opens = !self.has(&fold);
        match fold {
            Fold::Turn(id) => set(&mut self.turns, id, opens),
            Fold::Group(id) => set(&mut self.groups, id, opens),
            Fold::Call { id, is_alone } => {
                // When a second call comes, the group that they become stays open.
                if is_alone {
                    set(&mut self.groups, id.clone(), opens);
                }
                set(&mut self.calls, id, opens);
            }
            Fold::Row(id) => set(&mut self.rows, id, opens),
        }
    }

    pub(crate) fn has_group(&self, id: &str) -> bool {
        self.groups.contains(id)
    }

    pub(crate) fn close_group(&mut self, id: &str) {
        self.groups.remove(id);
    }

    pub(crate) fn has_call(&self, id: &str) -> bool {
        self.calls.contains(id)
    }

    /// Whether somebody looks into one of these calls, or into a group that starts with one.
    pub(crate) fn looks_into<'a>(&self, mut calls: impl Iterator<Item = &'a str>) -> bool {
        calls.any(|id| self.calls.contains(id) || self.groups.contains(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: &str, is_alone: bool) -> Fold {
        let id = id.into();
        Fold::Call { id, is_alone }
    }

    #[test]
    fn a_call_that_becomes_a_group_stays_open() {
        let mut opened = Opened::default();
        opened.toggle(call("a", true));
        assert!(opened.has(&Fold::Group("a".into())));
        opened.toggle(call("a", true));
        assert!(!opened.has(&Fold::Group("a".into())));
    }

    #[test]
    fn a_call_in_a_group_leaves_the_group_as_it_is() {
        let mut opened = Opened::default();
        opened.toggle(call("a", false));
        assert!(!opened.has(&Fold::Group("a".into())));
        assert!(opened.looks_into(["b", "a"].into_iter()));
        assert!(!opened.looks_into(["b"].into_iter()));
    }
}
