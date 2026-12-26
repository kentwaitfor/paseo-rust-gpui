//! What a person has opened in a chat.

use std::collections::{HashMap, HashSet};

use paseo_chat::Outcome;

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
        /// It is open until the user closes it.
        starts_open: bool,
    },
    /// The plan of an agent. It is as at first again when the user or the agent decides about it.
    Plan {
        id: String,
        outcome: Option<Outcome>,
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
    /// The ones that the user opened or closed.
    calls: HashMap<String, bool>,
    /// As above, with what was decided then.
    plans: HashMap<String, (Option<Outcome>, bool)>,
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
            Fold::Call {
                id, starts_open, ..
            } => self.calls.get(id).copied().unwrap_or(*starts_open),
            Fold::Plan { id, outcome } => {
                let own = self.plans.get(id).filter(|(of, _)| of == outcome);
                let is_good = !matches!(outcome, Some(Outcome::Rejected | Outcome::Canceled));
                own.map_or(is_good, |(_, is_open)| *is_open)
            }
            Fold::Row(id) => self.rows.contains(id),
        }
    }

    pub(crate) fn toggle(&mut self, fold: Fold) {
        let opens = !self.has(&fold);
        match fold {
            Fold::Turn(id) => set(&mut self.turns, id, opens),
            Fold::Group(id) => set(&mut self.groups, id, opens),
            Fold::Call { id, is_alone, .. } => {
                // When a second call comes, the group that they become stays open.
                if is_alone {
                    set(&mut self.groups, id.clone(), opens);
                }
                self.calls.insert(id, opens);
            }
            Fold::Plan { id, outcome } => {
                self.plans.insert(id, (outcome, opens));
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
        self.calls.get(id) == Some(&true)
    }

    /// Whether somebody looks into one of these calls, or into a group that starts with one.
    pub(crate) fn looks_into<'a>(&self, mut calls: impl Iterator<Item = &'a str>) -> bool {
        calls.any(|id| self.has_call(id) || self.groups.contains(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: &str, is_alone: bool) -> Fold {
        let id = id.into();
        Fold::Call {
            id,
            is_alone,
            starts_open: false,
        }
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

    #[test]
    fn a_thought_that_starts_open_keeps_no_turn_from_folding() {
        let thought = || Fold::Call {
            id: "a".into(),
            is_alone: true,
            starts_open: true,
        };
        let mut opened = Opened::default();
        assert!(opened.has(&thought()));
        assert!(!opened.looks_into(["a"].into_iter()));
        opened.toggle(thought());
        assert!(!opened.has(&thought()));
        opened.toggle(thought());
        assert!(opened.looks_into(["a"].into_iter()));
    }
}
