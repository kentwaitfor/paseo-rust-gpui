//! Breaks long lines where a browser does.

use crate::breaks::breaks;
use crate::diff::fragments::Shown;
use crate::diff::shaping;
use crate::diff::{Fragment, Ruler};

/// What happens to spaces at the end of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spaces {
    /// They need room, and may start a row. CSS calls it `break-spaces`.
    Stay,
    /// They need no room, however many there are.
    Hang,
}

/// The rows of a line. A word that is longer than a row is broken anywhere.
pub fn wrapped(line: &str, room: f64, spaces: Spaces, ruler: &impl Ruler) -> Vec<Fragment> {
    let shown = Shown::new(line);
    let count = shown.letters.len();
    let ends = shaping::ends(ruler, &shown.letters);
    let is_space = |at: usize| matches!(line.as_bytes()[shown.starts[at]], b' ' | b'\t');
    let mut may_start = vec![false; count + 1];
    for place in breaks(line) {
        if let Ok(at) = shown.starts.binary_search(&place) {
            may_start[at] = true;
        }
    }
    if spaces == Spaces::Stay {
        for (at, may_start) in may_start.iter_mut().enumerate().take(count).skip(1) {
            *may_start |= is_space(at - 1);
        }
    }
    let mut rows = Vec::new();
    let mut start = 0;
    loop {
        let before = if start == 0 { 0. } else { ends[start - 1] };
        // Half a pixel of rounding must not send a word to the next row.
        let fitting = ends[start..].partition_point(|end| *end - before <= room + 0.01);
        let mut end = start + fitting;
        if spaces == Spaces::Hang {
            while end < count && is_space(end) {
                end += 1;
            }
        }
        if end < count {
            let earlier = (start + 1..=end).rev().find(|at| may_start[*at]);
            end = earlier.unwrap_or(end.max(start + 1));
        }
        rows.push(shown.fragment(start..end, ruler));
        start = end;
        if start >= count {
            return rows;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Even;

    impl Ruler for Even {
        fn width(&self, text: &str) -> f64 {
            text.chars().count() as f64
        }
    }

    fn rows(line: &str, room: f64, spaces: Spaces) -> Vec<String> {
        let rows = wrapped(line, room, spaces, &Even);
        rows.into_iter().map(|row| row.text).collect()
    }

    #[test]
    fn words_stay_whole_if_they_fit() {
        let line = "one two three";
        assert_eq!(rows(line, 8., Spaces::Hang), ["one two ", "three"]);
        assert_eq!(rows(line, 7., Spaces::Hang), ["one two ", "three"]);
        assert_eq!(rows(line, 7., Spaces::Stay), ["one ", "two ", "three"]);
        assert_eq!(rows("abcdefg", 3., Spaces::Stay), ["abc", "def", "g"]);
        assert_eq!(rows("", 3., Spaces::Stay), [""]);
        assert_eq!(rows("ab", 0., Spaces::Stay), ["a", "b"]);
    }
}
