//! Lists that clients keep a copy of. Every change gets a number, so a client that was away asks
//! only for what came after the last number it has.

use std::collections::{BTreeMap, HashMap, HashSet};

/// How many removals are remembered. A client that is further behind reads the whole list again.
const REMOVALS: usize = 5000;

/// The latest state of each entry, by its id.
#[derive(Debug, Clone)]
pub struct Tracked<T> {
    entries: HashMap<String, (u64, T)>,
    /// The ids of entries that are gone, by the number of their removal.
    removed: BTreeMap<u64, String>,
    last: u64,
    forgotten: u64,
}

/// Why a client gets everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whole {
    /// It has no copy yet.
    New,
    /// Its numbers are from another count, such as one before a restart.
    OtherCount,
    /// It is too far behind.
    TooOld,
}

/// What a client needs to have the latest state.
#[derive(Debug, Clone, PartialEq)]
pub struct Update<T> {
    /// `None` if the client only gets what changed.
    pub whole: Option<Whole>,
    pub last: u64,
    /// In the order of their numbers.
    pub entries: Vec<(u64, T)>,
    pub removed: Vec<(u64, String)>,
}

impl<T> Default for Tracked<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            removed: BTreeMap::new(),
            last: 0,
            forgotten: 0,
        }
    }
}

impl<T: Clone + PartialEq> Tracked<T> {
    /// Notes the state of one entry, and returns the number of its last change.
    pub fn set(&mut self, id: &str, value: T) -> u64 {
        if let Some((seq, known)) = self.entries.get(id)
            && *known == value
        {
            return *seq;
        }
        self.last += 1;
        self.entries.insert(id.into(), (self.last, value));
        self.removed.retain(|_, removed| removed != id);
        self.last
    }

    /// Notes that one entry is gone, and returns the number of that.
    pub fn remove(&mut self, id: &str) -> u64 {
        if self.entries.remove(id).is_some() {
            self.last += 1;
            self.removed.insert(self.last, id.into());
            self.forget();
            return self.last;
        }
        let mut removed = self.removed.iter();
        let known = removed.find(|(_, removed)| *removed == id);
        known.map_or(self.last, |(seq, _)| *seq)
    }

    /// Notes the state of the whole list. Entries that are not in it are gone.
    pub fn set_all(&mut self, values: impl IntoIterator<Item = (String, T)>) {
        let mut there = HashSet::new();
        for (id, value) in values {
            self.set(&id, value);
            there.insert(id);
        }
        let gone = self.entries.keys().filter(|id| !there.contains(*id));
        let mut gone: Vec<_> = gone.cloned().collect();
        gone.sort_unstable();
        for id in gone {
            self.remove(&id);
        }
    }

    fn forget(&mut self) {
        while self.removed.len() > REMOVALS {
            if let Some((seq, _)) = self.removed.pop_first() {
                self.forgotten = seq;
            }
        }
    }

    pub fn last(&self) -> u64 {
        self.last
    }

    pub fn has(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    /// Everything after a number, or the whole list and why.
    pub fn read(&self, after: Result<u64, Whole>) -> Update<T> {
        let known = after.and_then(|after| {
            let usable = (self.forgotten..=self.last).contains(&after);
            usable.then_some(after).ok_or(Whole::TooOld)
        });
        let after = known.unwrap_or(0);
        let newer = self.entries.values().filter(|(seq, _)| *seq > after);
        let mut entries: Vec<_> = newer.cloned().collect();
        entries.sort_unstable_by_key(|(seq, _)| *seq);
        let removed = self.removed.range(after + 1..);
        Update {
            whole: known.err(),
            last: self.last,
            entries,
            removed: match known {
                Ok(_) => removed.map(|(seq, id)| (*seq, id.clone())).collect(),
                Err(_) => vec![],
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(names: &[&str]) -> Vec<(String, String)> {
        let entry = |name: &&str| (name[..1].to_owned(), (*name).to_owned());
        names.iter().map(entry).collect()
    }

    #[test]
    fn a_client_that_was_away_gets_only_what_changed() {
        let mut list = Tracked::default();
        list.set_all(all(&["a1", "b1", "c1"]));
        let first = list.read(Err(Whole::New));
        assert_eq!((first.whole, first.last), (Some(Whole::New), 3));
        assert_eq!(first.entries.len(), 3);

        list.set_all(all(&["a1", "b2"]));
        let next = list.read(Ok(first.last));
        assert_eq!((next.whole, next.last), (None, 5));
        assert_eq!(next.entries, [(4, "b2".into())]);
        assert_eq!(next.removed, [(5, "c".into())]);
        assert_eq!(list.set("b", "b2".into()), 4, "nothing changed");
        assert_eq!(list.read(Ok(5)).entries, []);
    }

    #[test]
    fn a_removal_has_one_number() {
        let mut list = Tracked::default();
        list.set_all(all(&["a1", "b1"]));
        assert_eq!((list.remove("a"), list.remove("a")), (3, 3));
        assert_eq!(list.set("b", "b2".into()), 4);
        assert_eq!(list.remove("a"), 3);
        assert_eq!(list.read(Ok(2)).removed, [(3, "a".into())]);
    }

    #[test]
    fn an_entry_that_comes_back_is_not_removed() {
        let mut list = Tracked::default();
        list.set_all(all(&["a1"]));
        list.set_all([]);
        list.set_all(all(&["a1"]));
        let next = list.read(Ok(1));
        assert_eq!(
            (next.entries, next.removed),
            (vec![(3, "a1".into())], vec![])
        );
    }

    #[test]
    fn a_number_that_cannot_be_used_brings_the_whole_list() {
        let mut list = Tracked::default();
        list.set_all(all(&["a1"]));
        assert_eq!(list.read(Ok(9)).whole, Some(Whole::TooOld));
        assert_eq!(list.read(Ok(9)).entries.len(), 1);
        let many = (0..=REMOVALS).map(|n| (n.to_string(), String::new()));
        list.set_all(many);
        list.set_all(all(&["a1"]));
        assert_eq!(list.read(Ok(1)).whole, Some(Whole::TooOld));
        assert_eq!(list.read(Ok(list.last())).whole, None);
    }
}
