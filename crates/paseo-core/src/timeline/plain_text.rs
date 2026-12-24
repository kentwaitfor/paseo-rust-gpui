//! Markdown without its marks, on one line. It follows the simple rules of Paseo's notices, which
//! see marks and not the structure, so that both daemons show the same text.

type Text = Vec<char>;

pub fn strip(markdown: &str) -> String {
    let mut text: Text = markdown.replace("\r\n", "\n").chars().collect();
    text = at_line_starts(&text, usize::MAX, |rest| fence(rest, '`'));
    text = at_line_starts(&text, usize::MAX, |rest| fence(rest, '~'));
    text = at_line_starts(&text, 3, heading);
    text = at_line_starts(&text, 3, quote);
    text = at_line_starts(&text, 3, list_item);
    text = at_line_starts(&text, 3, rule);
    text = anywhere(&text, |text, at| between(text, at, "`", |c| c != '`'));
    text = anywhere(&text, |text, at| between(text, at, "**", |c| c != '*'));
    text = anywhere(&text, |text, at| between(text, at, "__", |c| c != '_'));
    let inside = |c| c != '*' && c != '\n';
    text = anywhere(&text, |text, at| between(text, at, "*", inside));
    text = anywhere(&text, underlined);
    text = anywhere(&text, |text, at| between(text, at, "~~", |c| c != '~'));
    text = anywhere(&text, |text, at| link(text, at, true));
    text = anywhere(&text, |text, at| link(text, at, false));
    text = anywhere(&text, address);
    let text: String = text.into_iter().collect();
    let words: Vec<_> = text
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

/// What JavaScript takes for white space.
pub(crate) fn is_space(letter: char) -> bool {
    letter == '\u{feff}' || (letter.is_whitespace() && letter != '\u{85}')
}

fn count(text: &[char], fits: impl Fn(char) -> bool) -> usize {
    text.iter().take_while(|letter| fits(**letter)).count()
}

/// Removes marks at the start of lines, after at most this many spaces. `mark` returns the length of
/// the mark, if there is one.
fn at_line_starts(text: &[char], spaces: usize, mark: impl Fn(&[char]) -> Option<usize>) -> Text {
    let mut result = Text::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if at == 0 || text[at - 1] == '\n' {
            let indent = count(&text[at..], |letter| is_space(letter) && letter != '\n');
            let found = mark(&text[at + indent..]).filter(|_| indent <= spaces);
            // A mark is never empty, so this ends.
            if let Some(length) = found.filter(|length| *length > 0) {
                at += indent + length;
                continue;
            }
        }
        result.push(text[at]);
        at += 1;
    }
    result
}

fn fence(text: &[char], mark: char) -> Option<usize> {
    (count(text, |letter| letter == mark) >= 3).then(|| count(text, |letter| letter != '\n'))
}

/// A mark that needs white space after it, which goes too.
fn spaced(text: &[char], mark: usize) -> Option<usize> {
    let space = count(&text[mark..], is_space);
    (mark > 0 && space > 0).then_some(mark + space)
}

fn heading(text: &[char]) -> Option<usize> {
    let mark = count(text, |letter| letter == '#');
    spaced(text, mark).filter(|_| mark <= 6)
}

fn quote(text: &[char]) -> Option<usize> {
    let mark = count(text, |letter| letter == '>');
    let space = text.get(mark).is_some_and(|letter| is_space(*letter));
    (mark > 0).then_some(mark + usize::from(space))
}

fn list_item(text: &[char]) -> Option<usize> {
    if matches!(text.first(), Some('*' | '+' | '-')) {
        return spaced(text, 1);
    }
    let digits = count(text, |letter| letter.is_ascii_digit());
    let dot = digits > 0 && text.get(digits) == Some(&'.');
    dot.then(|| spaced(text, digits + 1)).flatten()
}

/// A line across the page: at least three marks and nothing else.
fn rule(text: &[char]) -> Option<usize> {
    let (mut at, mut marks, mut end) = (0, 0, None);
    while let Some('-' | '*' | '_') = text.get(at) {
        at += 1;
        marks += 1;
        let space = count(&text[at..], is_space);
        let ends = |at: &usize| text.get(*at).is_none_or(|letter| *letter == '\n');
        if marks >= 3 {
            end = (at..=at + space).rev().find(ends).or(end);
        }
        at += space;
    }
    end
}

/// Replaces what `find` finds, from left to right. It returns where the find ends, and the part
/// that stays.
fn anywhere(
    text: &[char],
    find: impl Fn(&[char], usize) -> Option<(usize, std::ops::Range<usize>)>,
) -> Text {
    let mut result = Text::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if let Some((end, stays)) = find(text, at) {
            result.extend_from_slice(&text[stays]);
            at = end;
        } else {
            result.push(text[at]);
            at += 1;
        }
    }
    result
}

type Found = Option<(usize, std::ops::Range<usize>)>;

fn between(text: &[char], at: usize, mark: &str, inside: impl Fn(char) -> bool) -> Found {
    let mark: Text = mark.chars().collect();
    let start = at + mark.len();
    if !text[at..].starts_with(&mark) {
        return None;
    }
    let end = start + count(&text[start..], inside);
    (end > start && text[end..].starts_with(&mark)).then(|| (end + mark.len(), start..end))
}

fn is_word(letter: Option<&char>) -> bool {
    letter.is_some_and(|letter| letter.is_alphabetic() || letter.is_numeric())
}

/// Text between underscores. Those between letters, as in `snake_case`, are no marks.
fn underlined(text: &[char], at: usize) -> Found {
    let before = at.checked_sub(1).and_then(|before| text.get(before));
    if text[at] != '_' || before == Some(&'_') || is_word(before) {
        return None;
    }
    let start = at + 1;
    let mut end = start;
    loop {
        match text.get(end) {
            None | Some('\n') => break,
            Some('_') => {
                let run = count(&text[end..], |letter| letter == '_');
                if !is_word(text.get(end - 1)) || !is_word(text.get(end + run)) {
                    break;
                }
                end += run;
            }
            Some(_) => end += 1,
        }
    }
    let after = text.get(end + 1);
    let closed = text.get(end) == Some(&'_') && after != Some(&'_') && !is_word(after);
    (closed && end > start).then_some((end + 1, start..end))
}

fn link(text: &[char], at: usize, picture: bool) -> Found {
    let open = if picture { "![" } else { "[" };
    let open: Text = open.chars().collect();
    if !text[at..].starts_with(&open) {
        return None;
    }
    let start = at + open.len();
    let end = start + count(&text[start..], |letter| letter != ']');
    if !text[end..].starts_with(&[']', '(']) || (end == start && !picture) {
        return None;
    }
    let mut to = end + 2;
    loop {
        match text.get(to)? {
            ')' => return Some((to + 1, start..end)),
            '(' => return None,
            '\\' => {
                text.get(to + 1).filter(|letter| **letter != '\n')?;
                to += 2;
            }
            _ => to += 1,
        }
    }
}

fn address(text: &[char], at: usize) -> Found {
    let start = at + 1;
    if text[at] != '<' {
        return None;
    }
    let end = start + count(&text[start..], |letter| letter != '>' && letter != '\n');
    (end > start && text.get(end) == Some(&'>')).then_some((end + 1, start..end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_go_and_text_stays() {
        let cases = [
            (
                "# Done\n\nAll **good** and *fine*.",
                "Done All good and fine.",
            ),
            ("```rust\nlet a = 1;\n```\nend", "let a = 1; end"),
            ("> said\n>> twice", "said twice"),
            ("- one\n* two\n12. three", "one two three"),
            ("a\n---\nb\n* * *\nc", "a b c"),
            ("run `cargo test` ~~now~~", "run cargo test now"),
            (
                "snake_case and _some_name_ and __init__",
                "snake_case and some_name and init",
            ),
            (
                "![pic](a.png) see [the **docs**](https://a.b/c\\)d)",
                "pic see the docs",
            ),
            ("[x](a(b)c) <https://a.b>", "[x](a(b)c) https://a.b"),
            ("2 * 3 * 4 and a_b_", "2  3  4 and a_b_"),
            ("#hash ####### seven", "#hash ####### seven"),
            ("    # code", "# code"),
            ("1. step\n\n     ```\n     run\n     ```", "step run"),
            ("", ""),
        ];
        for (markdown, plain) in cases {
            let plain: Vec<_> = plain.split_whitespace().collect();
            assert_eq!(strip(markdown), plain.join(" "), "{markdown}");
        }
    }
}
