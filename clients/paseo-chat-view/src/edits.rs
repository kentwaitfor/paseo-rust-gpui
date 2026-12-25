//! What changed in a list, so that everything else in it stays where it is.

use std::collections::HashMap;
use std::ops::Range;

/// Rows of the old list, and how many new ones take their place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    pub(crate) old: Range<usize>,
    pub(crate) new: Range<usize>,
}

/// The changes between two lists of IDs, from the end to the start, so that each one leaves the
/// places of the next ones as they are.
pub(crate) fn edits(old: &[&str], new: &[&str]) -> Vec<Edit> {
    let places: HashMap<_, _> = new.iter().enumerate().map(|(at, id)| (*id, at)).collect();
    let mut edits = vec![];
    let (mut old_end, mut new_end) = (0, 0);
    let mut note = |old: Range<usize>, new: Range<usize>| {
        if !old.is_empty() || !new.is_empty() {
            edits.push(Edit { old, new });
        }
    };
    for (at, id) in old.iter().enumerate() {
        // One that moved up counts as another one.
        let Some(place) = places.get(id).copied().filter(|place| *place >= new_end) else {
            continue;
        };
        note(old_end..at, new_end..place);
        (old_end, new_end) = (at + 1, place + 1);
    }
    note(old_end..old.len(), new_end..new.len());
    edits.reverse();
    edits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(old: &str, new: &str) {
        let split = |list: &str| -> Vec<String> { list.chars().map(String::from).collect() };
        let (old, new) = (split(old), split(new));
        let old_ids: Vec<_> = old.iter().map(String::as_str).collect();
        let new_ids: Vec<_> = new.iter().map(String::as_str).collect();
        let mut list = old.clone();
        for edit in edits(&old_ids, &new_ids) {
            list.splice(edit.old, new[edit.new].iter().cloned());
        }
        assert_eq!(list, new);
    }

    #[test]
    fn it_turns_one_list_into_the_other() {
        for (old, new) in [
            ("", ""),
            ("", "abc"),
            ("abc", ""),
            ("abc", "abcd"),
            ("abc", "xyabc"),
            ("pabcr", "pfr"),
            ("pfr", "pfabcr"),
            ("abcde", "xbyd"),
            ("abc", "cab"),
        ] {
            check(old, new);
        }
    }

    #[test]
    fn what_stays_is_not_touched() {
        let edits = edits(&["a", "b", "c"], &["0", "a", "b", "x", "c"]);
        let expected = [(2..2, 3..4), (0..0, 0..1)].map(|(old, new)| Edit { old, new });
        assert_eq!(edits, expected);
    }
}
