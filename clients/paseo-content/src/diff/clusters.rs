//! Which code points belong together, as CodeMirror finds them. Unicode's own rules join a few more.

use std::ops::Range;

use icu_segmenter::GraphemeClusterSegmenter;

const JOINER: char = '\u{200d}';

/// Where the letter that starts at `at` ends.
pub fn next(text: &str, at: usize) -> usize {
    next_with(text, at, extends)
}

fn next_with(text: &str, at: usize, extends: impl Fn(char) -> bool) -> usize {
    let mut rest = text[at..].char_indices().peekable();
    let Some((_, mut before)) = rest.next() else {
        return at;
    };
    let mut flags = usize::from(is_flag_half(before));
    while let Some((offset, c)) = rest.peek().copied() {
        let is_pair = is_flag_half(c) && flags % 2 == 1;
        if before != JOINER && c != JOINER && !extends(c) && !is_pair {
            return at + offset;
        }
        flags = if is_flag_half(c) { flags + 1 } else { 0 };
        before = c;
        rest.next();
    }
    text.len()
}

/// Where the letter that ends at `at` starts.
pub fn before(text: &str, at: usize) -> usize {
    before_with(text, at, extends)
}

/// The same, but an accent or a color of skin is on its own. `None` at the start of the text.
pub fn before_mark(text: &str, at: usize) -> Option<usize> {
    if at == 0 {
        return None;
    }
    let start = before_with(text, at, |_| false);
    // It only says how the letter before it is drawn.
    let is_variation = |c| matches!(c, '\u{fe00}'..='\u{fe0f}');
    Some(if text[start..at].contains(is_variation) {
        before_with(text, start, |_| false)
    } else {
        start
    })
}

fn before_with(text: &str, at: usize, extends: impl Fn(char) -> bool + Copy) -> usize {
    // Between two plain letters there is always a boundary, so the search starts there.
    let bytes = &text.as_bytes()[..at];
    let plain = bytes.windows(2).rposition(<[u8]>::is_ascii);
    let mut start = plain.map_or(0, |place| place + 1);
    loop {
        let end = next_with(text, start, extends);
        if end >= at {
            return start;
        }
        start = end;
    }
}

/// All places between letters, with both ends of the text.
fn boundaries(text: &str) -> Vec<usize> {
    let mut boundaries = vec![0];
    let mut at = 0;
    while at < text.len() {
        at = next(text, at);
        boundaries.push(at);
    }
    boundaries
}

fn is_flag_half(c: char) -> bool {
    matches!(c, '\u{1f1e6}'..='\u{1f1ff}')
}

/// Whether it belongs to any letter before it.
fn extends(c: char) -> bool {
    // CodeMirror's table ends there. After that come tags, which emoji of flags have.
    if !('\u{300}'..'\u{30000}').contains(&c) {
        return false;
    }
    let mut letters = [b'a'; 5];
    let length = 1 + c.encode_utf8(&mut letters[1..]).len();
    let joined = std::str::from_utf8(&letters[..length]).expect("two code points");
    GraphemeClusterSegmenter::new()
        .segment_str(joined)
        .nth(1)
        .is_some_and(|end| end == length)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Word,
    Space,
    Other,
}

pub fn category(letter: &str) -> Category {
    if letter.chars().all(crate::characters::is_space) {
        Category::Space
    } else if letter
        .chars()
        .any(|c| c.is_alphabetic() || c.is_numeric() || c == '_')
    {
        Category::Word
    } else {
        Category::Other
    }
}

/// What a double click on the letter at `at` selects: a word, or the spaces or the signs that stand together.
pub fn word_at(text: &str, at: usize) -> Range<usize> {
    let boundaries = boundaries(text);
    let Some(last) = boundaries.len().checked_sub(2) else {
        return 0..0;
    };
    let is_like = |category: Category| {
        let letters = boundaries.windows(2).map(|ends| &text[ends[0]..ends[1]]);
        letters.map(move |letter| self::category(letter) == category)
    };
    let letter = boundaries[..=last].partition_point(|start| *start <= at) - 1;
    let category = category(&text[boundaries[letter]..boundaries[letter + 1]]);
    let like: Vec<bool> = is_like(category).collect();
    let before = like[..letter]
        .iter()
        .rev()
        .take_while(|like| **like)
        .count();
    let after = like[letter..].iter().take_while(|like| **like).count();
    boundaries[letter - before]..boundaries[letter + after]
}
