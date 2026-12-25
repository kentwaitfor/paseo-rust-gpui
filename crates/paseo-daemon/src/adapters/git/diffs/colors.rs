//! Which part of a changed line has which color.

use std::collections::BTreeMap;

use paseo_core::git::{Hunk, Side};
use paseo_highlight::{Language, MAX_SOURCE_BYTES, Styles, Token, highlight_unless};

/// In UTF-16 units, as JavaScript counts. Longer lines have no colors.
const LONGEST_LINE: usize = 10_000;

/// A piece of a line, up to where the next one begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub styles: Option<Styles>,
    /// In bytes.
    pub length: usize,
}

/// The colors of each line of a hunk. `None` for a line without any.
pub type Runs = Vec<Option<Vec<Run>>>;

/// Whether to look for colors at all.
pub fn is_colored(path: &str, hunks: &[Hunk]) -> bool {
    let mut lines = hunks.iter().flat_map(|hunk| &hunk.lines);
    Language::of_file(path).is_some() && !lines.any(|line| is_long(&line.text))
}

/// Colors the hunks of a file. The whole text of each side gives the best colors. Without one, the lines
/// of the hunks have to do. Takes a moment for a large file.
pub fn color(path: &str, hunks: &[Hunk], old: Option<&str>, new: Option<&str>) -> Vec<Runs> {
    let none = || hunks.iter().map(|hunk| vec![None; hunk.lines.len()]);
    let (mut old, mut new) = (of_file(path, old), of_file(path, new));
    let texts = [Side::Old, Side::New].map(|side| Text::of(hunks, side));
    if old.is_none() || new.is_none() {
        let of_hunks = texts.each_ref().map(|text| {
            let text = text.as_ref()?;
            Colored::new(&text.content, path, text.first)
        });
        let [Some(old_lines), Some(new_lines)] = of_hunks else {
            return none().collect();
        };
        old = old.or(Some(old_lines));
        new = new.or(Some(new_lines));
    }
    let (Some(old), Some(new)) = (old, new) else {
        return none().collect();
    };
    let hunks = hunks.iter().map(|hunk| {
        let lines = hunk.numbered();
        let lines = lines.map(|(line, before, now)| {
            // An unchanged line is on both sides, and the new one counts.
            let colored = match now {
                Some(number) => new.line(number),
                None => old.line(before?),
            };
            runs(colored?, &line.text)
        });
        lines.collect()
    });
    hunks.collect()
}

fn of_file<'a>(path: &str, text: Option<&'a str>) -> Option<Colored<'a>> {
    let text = text.filter(|text| text.len() <= MAX_SOURCE_BYTES);
    let text = text.filter(|text| !text.split('\n').any(is_long))?;
    Colored::new(text, path, 1)
}

fn is_long(line: &str) -> bool {
    line.len() > LONGEST_LINE && line.encode_utf16().count() > LONGEST_LINE
}

/// The lines of one side, as far as the hunks have them.
struct Text {
    first: u32,
    content: String,
}

impl Text {
    /// `None` if this is too much to color.
    fn of(hunks: &[Hunk], side: Side) -> Option<Self> {
        let lines = hunks.iter().flat_map(|hunk| hunk.side(side));
        let lines: BTreeMap<u32, &str> = lines.collect();
        let first = lines.keys().next().copied().unwrap_or(0);
        let last = lines.keys().next_back().copied().unwrap_or(0);
        let bytes: usize = lines.values().map(|line| line.len() + 1).sum();
        if (last - first) as usize > MAX_SOURCE_BYTES || bytes > MAX_SOURCE_BYTES {
            return None;
        }
        let mut content = String::with_capacity(bytes);
        for number in first..=last {
            if number > first {
                content.push('\n');
            }
            content.push_str(lines.get(&number).copied().unwrap_or_default());
        }
        Some(Self { first, content })
    }
}

struct Colored<'a> {
    first: u32,
    lines: Vec<Vec<Token<'a>>>,
}

impl<'a> Colored<'a> {
    fn new(text: &'a str, path: &str, first: u32) -> Option<Self> {
        let lines = highlight_unless(text, path, || false)?;
        Some(Self { first, lines })
    }

    fn line(&self, number: u32) -> Option<&[Token<'a>]> {
        let place = number.checked_sub(self.first)?;
        self.lines.get(place as usize).map(Vec::as_slice)
    }
}

/// `None` if the colored line is another one, because the file has changed since.
fn runs(tokens: &[Token<'_>], line: &str) -> Option<Vec<Run>> {
    let mut rest = line;
    let mut runs = Vec::new();
    for token in tokens {
        // Git can leave out the carriage return that the file has at the end of a line.
        let text = match token.text.strip_prefix(rest) {
            Some("\r") => rest,
            _ => token.text,
        };
        rest = rest.strip_prefix(text)?;
        if !text.is_empty() {
            runs.push(Run {
                styles: token.styles.clone(),
                length: text.len(),
            });
        }
    }
    rest.is_empty().then_some(runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(section: &str) -> Vec<Hunk> {
        Hunk::read(section)
    }

    fn shown(hunks: &[Hunk], colors: &[Runs]) -> Vec<String> {
        let lines = hunks.iter().zip(colors).flat_map(|(hunk, colors)| {
            let lines = hunk.lines.iter().zip(colors);
            lines.map(|(line, runs)| {
                let Some(runs) = runs else {
                    return "none".into();
                };
                let mut rest = line.text.as_str();
                let mut shown = String::new();
                for run in runs {
                    let (text, others) = rest.split_at(run.length);
                    let style = run.styles.as_ref().map(|styles| styles.to_string());
                    shown += &format!("[{text}|{}]", style.unwrap_or_default());
                    rest = others;
                }
                shown
            })
        });
        lines.collect()
    }

    #[test]
    fn the_whole_file_tells_what_a_line_is() {
        let hunks = read("@@ -2 +2 @@\n-one\n+two\n");
        let text = |word: &str| format!("/*\n{word}\n*/\n");
        let (old, new) = (text("one"), text("two"));
        let colors = color("a.ts", &hunks, Some(&old), Some(&new));
        let comments = ["none", "[one|comment]", "[two|comment]"];
        assert_eq!(shown(&hunks, &colors), comments);
        let alone = color("a.ts", &hunks, None, Some(&new));
        assert_eq!(shown(&hunks, &alone)[2], comments[2]);
        assert_ne!(shown(&hunks, &alone)[1], comments[1]);
    }

    #[test]
    fn a_line_that_is_different_in_the_file_has_no_colors() {
        let hunks = read("@@ -1,2 +1,3 @@\n a\n+b\n+\n c\n");
        let colors = color("a.ts", &hunks, Some("a\nc\n"), Some("a\r\nx\r\n\r\nc"));
        assert_eq!(colors[0][1].as_ref().map(Vec::len), Some(1));
        assert_eq!(colors[0][2], None);
        assert_eq!(colors[0][3], Some(vec![]));
        assert!(colors[0][4].is_some());
    }

    #[test]
    fn some_files_have_no_colors() {
        let hunks = read("@@ -1 +1 @@\n-a\n+b\n");
        assert!(is_colored("a.ts", &hunks));
        assert!(!is_colored("a.unknown", &hunks));
        let long = "x".repeat(LONGEST_LINE + 1);
        assert!(!is_colored(
            "a.ts",
            &read(&format!("@@ -1 +1 @@\n+{long}\n"))
        ));
    }
}
