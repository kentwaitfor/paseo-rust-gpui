//! Where a line of text may end. This follows Chromium, which draws the original.

use std::borrow::Cow;

use icu_segmenter::LineSegmenter;
use icu_segmenter::options::{LineBreakOptions, LineBreakStrictness};

/// The places before which a new line may start, in order. White space stays on the line before.
pub(crate) fn breaks(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    // Only needed where there is more than ASCII.
    let standard = if text.is_ascii() {
        Vec::new()
    } else {
        standard(text)
    };
    let mut standard = standard.into_iter().peekable();
    let mut breaks = Vec::new();
    for at in 1..bytes.len() {
        if !text.is_char_boundary(at) {
            continue;
        }
        let (before, after) = (bytes[at - 1], bytes[at]);
        while standard.next_if(|place| *place < at).is_some() {}
        let may_break = if is_space(after) {
            false
        } else if is_space(before) {
            true
        } else if let (b'!'..=0x7f, b'!'..=0x7f) = (before, after) {
            between_ascii((at > 1).then(|| bytes[at - 2]), before, after)
        } else {
            let is_standard = standard.peek() == Some(&at);
            let is_after_break = |mark: char| breaks.last() == Some(&(at - mark.len_utf8()));
            newer_rule(&text[..at], &text[at..], is_after_break).unwrap_or(is_standard)
        };
        if may_break {
            breaks.push(at);
        }
    }
    breaks
}

/// What Unicode says, in the version of the library.
fn standard(text: &str) -> Vec<usize> {
    let mut options = LineBreakOptions::default();
    options.strictness = Some(LineBreakStrictness::Normal);
    LineSegmenter::new_for_non_complex_scripts(options)
        .segment_str(&with_plain_quotes(text))
        .collect()
}

/// Quotes between East Asian characters are brackets in newer versions of Unicode (LB19a). The
/// brackets that stand for them are as long, so that the places stay the same.
fn with_plain_quotes(text: &str) -> Cow<'_, str> {
    if !text.contains(['‘', '’', '“', '”', '«']) {
        return text.into();
    }
    let mut plain = String::with_capacity(text.len());
    let mut before = None;
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        let is_among_wide = before.is_some_and(is_wide) && rest.clone().next().is_some_and(is_wide);
        plain.push(match c {
            '‘' | '“' if is_among_wide => '（',
            '’' | '”' if is_among_wide => '）',
            '«' if is_among_wide => '¿',
            _ => c,
        });
        before = Some(c);
    }
    plain.into()
}

/// What newer versions of Unicode say, where the library's still differs.
fn newer_rule(before: &str, after: &str, is_after_break: impl Fn(char) -> bool) -> Option<bool> {
    let mut earlier = before.chars();
    let last = earlier.next_back()?;
    let earlier = earlier.next_back();
    let mut next = after.chars();
    let first = next.next()?;
    // LB25: signs of amounts stay only with numbers.
    if is_sign(first) {
        let inner = before
            .strip_suffix(|c| c == ')' || is_wide_closing(c))
            .unwrap_or(before);
        let number = inner.trim_end_matches(['/', ',', '.', ':', ';']);
        if number.len() < before.len() && number.ends_with(|c: char| c.is_ascii_digit()) {
            return Some(false);
        }
        if is_closing(last) {
            return Some(true);
        }
    }
    if is_sign(last) && is_opening(first) {
        return Some(!next.next().is_some_and(|c| c.is_ascii_digit()));
    }
    // LB19a, where no bracket is as short as the quote.
    if last == '»' && earlier.is_some_and(is_wide) && is_wide(first) && !is_closing(first) {
        return Some(!matches!(first, '！' | '？' | '：' | '；'));
    }
    // LB20a: a hyphen at the start of a word stays with it.
    if matches!(last, '-' | '\u{2010}' | '\u{2012}' | '\u{2013}') && is_letter(first) {
        let is_start = is_after_break(last)
            || earlier.is_none_or(|c| c.is_whitespace() || matches!(c, '\u{200b}' | '\u{2011}'));
        return is_start.then_some(false);
    }
    None
}

fn is_opening(c: char) -> bool {
    matches!(
        c,
        '(' | '[' | '{' | '（' | '［' | '｛' | '「' | '『' | '【' | '〈' | '《' | '〔'
    )
}

fn is_closing(c: char) -> bool {
    matches!(c, ')' | ']' | '}') || is_wide_closing(c)
}

fn is_wide_closing(c: char) -> bool {
    matches!(
        c,
        '）' | '］' | '｝' | '」' | '』' | '】' | '〉' | '》' | '〕'
    ) || matches!(c, '、' | '。' | '，' | '．')
}

fn is_sign(c: char) -> bool {
    matches!(
        c,
        '+' | '\\' | '$' | '%' | '¢'..='¥' | '°' | '±' | '‰' | '′' | '″' | '№' | '−'
    ) || matches!(c, '\u{20a0}'..='\u{20cf}')
}

fn is_letter(c: char) -> bool {
    !is_wide(c) && (c.is_alphabetic() || "_<=>@#&*^`~|×·•→²½§".contains(c))
}

fn is_wide(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe6f}' | '\u{ff00}'..='\u{ff60}'
        | '\u{ffe0}'..='\u{ffe6}' | '\u{1f300}'..='\u{1faff}' | '\u{20000}'..='\u{3fffd}')
}

pub(crate) fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n')
}

/// Browsers have a table of their own for ASCII, in which an address or a path stays in one piece.
fn between_ascii(earlier: Option<u8>, before: u8, after: u8) -> bool {
    let is_open = matches!(after, b'(' | b'<' | b'[' | b'{');
    let is_word = after.is_ascii_alphanumeric();
    match before {
        // Otherwise it may be a minus.
        b'-' if after.is_ascii_digit() => earlier.is_some_and(|c| c.is_ascii_alphanumeric()),
        b'-' => is_open || is_word || b"\"#%&'*+-=>@\\^_`|~".contains(&after),
        b'?' => is_open || is_word || b"#$%&*+-=>@\\^_`|~".contains(&after),
        b'!' | b'"' | b'#' | b'%' | b'&' | b')' | b'*' | b'+' | b',' | b'.' | b':' | b';'
        | b'=' | b'>' | b'\\' | b']' | b'|' | b'}' | b'~' => is_open,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::breaks;

    #[test]
    fn breaks_lines_where_chromium_does() {
        let recorded = include_str!("../../tests/original-breaks.jsonl");
        let mut wrong = Vec::new();
        for line in recorded.lines() {
            let (text, expected): (String, Vec<usize>) =
                serde_json::from_str(line).expect("a text and its breaks");
            let found = breaks(&text);
            if found != expected {
                wrong.push(format!("{text:?}: {found:?} instead of {expected:?}"));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} differ:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }
}
