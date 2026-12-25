//! Numbers for the rows of a chat, so that a selection knows which of two texts comes first.

use std::collections::HashMap;

/// Between two rows, so that there is room for others when something is opened there.
const STEP: usize = 1 << 24;
/// Older rows come in above the first one.
const FIRST: usize = usize::MAX / 2;

/// A row keeps its number while it is there. A later row has a larger one.
#[derive(Debug, Default)]
pub(crate) struct Order {
    rows: Vec<String>,
    numbers: HashMap<String, usize>,
}

impl Order {
    /// Whether these are the rows that it knows.
    pub(crate) fn is_of<'a>(&self, rows: impl IntoIterator<Item = &'a str>) -> bool {
        self.rows.iter().map(String::as_str).eq(rows)
    }

    /// Takes these rows, each of them once, and tells which numbers are not valid any more.
    pub(crate) fn set(&mut self, rows: Vec<String>) -> Vec<String> {
        let old = std::mem::take(&mut self.numbers);
        let mut last = None;
        // A row that has moved gets another number.
        let kept: Vec<_> = rows
            .iter()
            .map(|row| {
                let number = old.get(row).copied();
                let number = number.filter(|number| last.is_none_or(|last| *number > last));
                last = number.or(last);
                number
            })
            .collect();
        let numbers = filled(&kept);
        self.numbers = rows.iter().cloned().zip(numbers).collect();
        self.rows = rows;
        let is_other = |(row, number): (String, usize)| {
            (self.numbers.get(&row) != Some(&number)).then_some(row)
        };
        old.into_iter().filter_map(is_other).collect()
    }

    pub(crate) fn number(&self, row: &str) -> Option<usize> {
        self.numbers.get(row).copied()
    }
}

/// Puts numbers in the gaps.
fn filled(kept: &[Option<usize>]) -> Vec<usize> {
    let mut all = Vec::with_capacity(kept.len());
    while all.len() < kept.len() {
        let start = all.len();
        if let Some(number) = kept[start] {
            all.push(number);
            continue;
        }
        let gap = kept[start..].iter().take_while(|own| own.is_none()).count();
        let before = all.last().copied();
        let after = kept.get(start + gap).copied().flatten();
        let (first, step) = match (before, after) {
            (None, None) => (FIRST, STEP),
            (Some(before), None) => (before + STEP, STEP),
            (None, Some(after)) => (after - STEP * gap, STEP),
            (Some(before), Some(after)) => {
                let step = (after - before) / (gap + 1);
                (before + step, step)
            }
        };
        all.extend((0..gap).map(|at| first + at * step));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(order: &mut Order, rows: &str) -> Vec<String> {
        let gone = order.set(rows.chars().map(String::from).collect());
        let numbers: Vec<_> = rows
            .chars()
            .map(|row| order.number(&row.to_string()).expect("it has one"))
            .collect();
        assert!(numbers.is_sorted_by(|a, b| a < b), "{rows}: {numbers:?}");
        gone
    }

    #[test]
    fn rows_keep_their_numbers_when_others_come() {
        let mut order = Order::default();
        assert!(set(&mut order, "dh").is_empty());
        let before = order.number("d");
        for rows in ["dhi", "abdhi", "abdefghi"] {
            assert!(set(&mut order, rows).is_empty(), "{rows}");
        }
        assert_eq!(order.number("d"), before);
    }

    #[test]
    fn it_tells_what_is_gone_or_has_moved() {
        let mut order = Order::default();
        set(&mut order, "abc");
        assert_eq!(set(&mut order, "ac"), ["b"]);
        assert_eq!(set(&mut order, "ca"), ["a"]);
    }
}
