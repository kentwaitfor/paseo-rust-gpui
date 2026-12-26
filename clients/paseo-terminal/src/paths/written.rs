//! Finds what looks like a path in a line of text, with the place in the file that follows it.
//!
//! Adapted from Paseo's `terminal-local-link-parsing.ts`, which adapted it from Visual Studio Code.

use std::ops::Range;
use std::sync::LazyLock;

use regex::{Captures, Regex};

/// What JavaScript means by `\s`.
const SPACE: &str = r"\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";

/// A place in a file, in the many ways in which programs write it.
static PLACE: LazyLock<Regex> = LazyLock::new(|| {
    let ways = [
        // `:12`, `:12:3`, `", 12`, `#12`, `:12:3-14.5`
        r#"(?::|#| |['"],|, )(?<row0>[0-9]+)(?:[:.](?<col0>[0-9]+)(?:-(?:(?<rowend0>[0-9]+)\.)?(?<colend0>[0-9]+))?)?"#,
        // `", line 12, column 3`, ` on line 12`, `: lines 12-14`
        r#"['"]?(?:,? |: ?| on )lines? (?<row1>[0-9]+)(?:-(?<rowend1>[0-9]+))?(?:,? (?:col(?:umn)?|characters?) (?<col1>[0-9]+)(?:-(?<colend1>[0-9]+))?)?"#,
        // `(12)`, `[12, 3]`
        r":? ?[\[(](?<row2>[0-9]+)(?:(?:, ?|:)(?<col2>[0-9]+))?[\])]",
    ];
    pattern(&ways.join("|").replace(' ', r"[\u{a0} ]"))
});

static UNIX_PATH: LazyLock<Regex> = LazyLock::new(|| {
    let not = r#"\x00<>?!`&*()'":;\\"#;
    pattern(&format!(
        r"(?:\.\.?|~|file://|[^{SPACE}{not}\[\]][^{SPACE}{not}]*)?(?:/[^{SPACE}{not}]+)+"
    ))
});

static WINDOWS_PATH: LazyLock<Regex> = LazyLock::new(|| {
    let not = r#"\x00<>?|/!`&*()'":;"#;
    pattern(&format!(
        r"(?:(?:\\\\\?\\|file:///)?[a-zA-Z]:|\.\.?|~|[^{SPACE}{not}\[\]][^{SPACE}{not}]*)?(?:[\\/][^{SPACE}{not}]+)+"
    ))
});

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the tests use it")
}

/// The numbers of a place in a file, as they were written. Paseo takes 0 for none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Place {
    all: Range<usize>,
    row: Option<u64>,
    column: Option<u64>,
    last_row: Option<u64>,
    last_column: Option<u64>,
}

impl Place {
    fn new(found: &Captures) -> Self {
        let number = |names: &[&str]| {
            let found = names.iter().find_map(|name| found.name(name))?;
            Some(found.as_str().parse().unwrap_or(u64::MAX)).filter(|number| *number > 0)
        };
        Self {
            all: found.get(0).map(|all| all.range()).unwrap_or_default(),
            row: number(&["row0", "row1", "row2"]),
            column: number(&["col0", "col1", "col2"]),
            last_row: number(&["rowend0", "rowend1"]),
            last_column: number(&["colend0", "colend1"]),
        }
    }
}

/// A path in a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Written<'a> {
    pub path: &'a str,
    /// In the line.
    start: usize,
    /// Where the quotes before it begin.
    quotes: Option<usize>,
    place: Option<Place>,
}

impl Written<'_> {
    /// With the quotes before it and the place behind it.
    pub fn all(&self) -> Range<usize> {
        self.quotes.unwrap_or(self.start)..self.end()
    }

    fn end(&self) -> usize {
        let place = self.place.as_ref().map(|place| place.all.end);
        place.unwrap_or(self.start + self.path.len())
    }

    /// With the place in one certain way, such as `main.rs:12:3`. `None` if the path ends like a
    /// sentence.
    pub fn text(&self) -> Option<String> {
        if self.path.is_empty() || self.path.ends_with(['[', ']', '"', '\'', '.']) {
            return None;
        }
        let mut text = self.path.to_owned();
        let place = self.place.clone().unwrap_or_default();
        if let Some(row) = place.row {
            text += &format!(":{row}");
            if let Some(column) = place.column {
                text += &format!(":{column}");
            }
            if let Some(last) = place.last_row {
                text += &format!("-{last}");
                if let Some(column) = place.last_column {
                    text += &format!(":{column}");
                }
            }
        }
        Some(text)
    }
}

/// Those with a place behind them come before others in the same letters.
pub(super) fn find(line: &str) -> Vec<Written<'_>> {
    let places = PLACE.captures_iter(line).map(|found| Place::new(&found));
    let mut all: Vec<_> = places.flat_map(|place| before(line, &place)).collect();
    for pattern in [&UNIX_PATH, &WINDOWS_PATH] {
        for path in without_place(line, pattern) {
            let is_taken = |other: &Written| path.start < other.end() && path.end() > other.start;
            if !all.iter().any(is_taken) {
                all.push(path);
            }
        }
        all.sort_by_key(|path| path.start);
    }
    all
}

/// The path that ends where this place begins. If there are brackets in it, it may also begin after
/// one of them.
fn before<'a>(line: &'a str, place: &Place) -> Vec<Written<'a>> {
    let before = &line[..place.all.start];
    let ends = |one: char| is_space(one) || "|<>".contains(one);
    let word = before.rfind(ends).map_or(before, |at| {
        let end = before[at..].chars().next().map_or(0, char::len_utf8);
        &before[at + end..]
    });
    let word = word.trim_start_matches(['[', '(', '{']);
    let path = word.trim_start_matches(['\'', '"']);
    if path.chars().all(is_space) {
        return vec![];
    }
    let start = before.len() - path.len();
    let quotes = &word[..word.len() - path.len()];
    // Only the last one belongs to the path if the same one ends it.
    let is_closed = quotes.chars().next_back() == line[place.all.start..].chars().next();
    let quotes = match (quotes.len(), is_closed) {
        (0, _) => None,
        (_, true) => Some(start - 1),
        (length, false) => Some(start - length),
    };
    let from = |at: usize| Written {
        path: &path[at..],
        start: start + at,
        quotes,
        place: Some(place.clone()),
    };
    let brackets = path.match_indices(['[', '(']).map(|(at, _)| at + 1);
    let brackets = brackets.filter(|at| !path[*at..].starts_with([']', ')']));
    [0].into_iter().chain(brackets).map(from).collect()
}

fn without_place<'a>(line: &'a str, pattern: &'a Regex) -> impl Iterator<Item = Written<'a>> {
    pattern.find_iter(line).map(move |found| {
        let (mut path, mut start) = (found.as_str(), found.start());
        // Git writes these before the paths of a change.
        let is_side = line.starts_with("--- a/") || line.starts_with("+++ b/");
        let is_head = line.starts_with("diff --git");
        if is_side && start == 4 || is_head && (path.starts_with("a/") || path.starts_with("b/")) {
            path = &path[2..];
            start += 2;
        }
        Written {
            path,
            start,
            quotes: None,
            place: None,
        }
    })
}

/// As JavaScript knows them.
fn is_space(one: char) -> bool {
    one == '\u{feff}' || one.is_whitespace() && one != '\u{85}'
}

#[cfg(test)]
mod tests {
    use super::find;

    #[test]
    fn it_knows_many_ways_to_write_a_place() {
        for (line, text) in [
            ("at src/main.rs:12:3", "src/main.rs:12:3"),
            ("File \"/a/b.py\", line 7", "/a/b.py:7"),
            ("b.ts(4,5): error", "b.ts:4:5"),
            ("see a.md on line 9, column 2", "a.md:9:2"),
            ("a.rs:3:1-5.8", "a.rs:3:1-5:8"),
            ("+++ b/src/lib.rs", "src/lib.rs"),
            (r"C:\x\y.txt", r"C:\x\y.txt"),
        ] {
            let found: Vec<_> = find(line).iter().filter_map(super::Written::text).collect();
            assert!(found.iter().any(|found| found == text), "{line}: {found:?}");
        }
        assert_eq!(find("nothing here"), []);
    }
}
