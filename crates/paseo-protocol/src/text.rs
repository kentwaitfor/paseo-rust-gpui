//! Half characters in text.
//!
//! JavaScript text can hold half of a character such as an emoji, and Paseo can cut a streamed
//! reply in the middle of one. It then sends an escape like `\ud83d` with no second half, which
//! `serde_json` refuses and a Rust `String` cannot store.
//!
//! [`from_wire`] swaps each such half for a placeholder: one of the 2,048 highest code points,
//! which are set aside for private use. [`to_wire`] swaps it back, and [`push`] joins two halves
//! that meet. Real text using those code points would be changed, which is accepted because
//! nothing assigns them a meaning.

use std::borrow::Cow;

const PLACEHOLDER: u32 = 0x10_F800;
const HALF: u32 = 0xD800;
const SECOND_HALF: u32 = 0xDC00;

/// The four hex digits after `\u` at `at`, if an escape starts there.
fn escape_at(json: &[u8], at: usize) -> Option<u32> {
    let digits = json.get(at..at + 6)?.strip_prefix(b"\\u")?;
    if !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
}

/// Replaces half characters in JSON text with placeholders. Text without any is not copied.
pub fn from_wire(json: &str) -> Cow<'_, str> {
    let bytes = json.as_bytes();
    let mut out = String::new();
    let mut copied = 0;
    let mut at = 0;
    while let Some(offset) = json[at..].find('\\') {
        at += offset;
        match escape_at(bytes, at) {
            Some(code) if (HALF..SECOND_HALF).contains(&code) => {
                let paired = escape_at(bytes, at + 6)
                    .is_some_and(|next| (SECOND_HALF..0xE000).contains(&next));
                if paired {
                    at += 12;
                    continue;
                }
                out.push_str(&json[copied..at]);
                out.push(placeholder(code));
                at += 6;
                copied = at;
            }
            Some(code) if (SECOND_HALF..0xE000).contains(&code) => {
                out.push_str(&json[copied..at]);
                out.push(placeholder(code));
                at += 6;
                copied = at;
            }
            Some(_) => at += 6,
            // A two-character escape such as `\\` or `\n`. The second one is always ASCII in
            // valid JSON; stepping by its real length keeps invalid input from panicking.
            None => at += 1 + json[at + 1..].chars().next().map_or(0, char::len_utf8),
        }
    }
    if copied == 0 {
        return Cow::Borrowed(json);
    }
    out.push_str(&json[copied..]);
    Cow::Owned(out)
}

/// Turns placeholders in JSON text back into the escapes they stand for.
pub fn to_wire(json: String) -> String {
    if !json.chars().any(|c| half_of(c).is_some()) {
        return json;
    }
    let mut out = String::with_capacity(json.len() + 8);
    for c in json.chars() {
        match half_of(c) {
            Some(code) => out.push_str(&format!("\\u{code:04x}")),
            None => out.push(c),
        }
    }
    out
}

/// Adds the next piece of a stream, joining a character that was cut between the two pieces.
pub fn push(text: &mut String, piece: &str) {
    let first = text
        .chars()
        .next_back()
        .and_then(half_of)
        .filter(|code| *code < SECOND_HALF);
    let second = piece
        .chars()
        .next()
        .and_then(half_of)
        .filter(|code| *code >= SECOND_HALF);
    if let (Some(first), Some(second)) = (first, second) {
        let code = 0x1_0000 + ((first - HALF) << 10) + (second - SECOND_HALF);
        text.pop();
        text.extend(char::from_u32(code));
        text.push_str(&piece[4..]);
    } else {
        text.push_str(piece);
    }
}

/// How many UTF-16 units JavaScript counts in this text. A placeholder stands for one.
pub fn js_length(text: &str) -> usize {
    text.chars()
        .map(|c| {
            if half_of(c).is_some() {
                1
            } else {
                c.len_utf16()
            }
        })
        .sum()
}

fn placeholder(code: u32) -> char {
    char::from_u32(PLACEHOLDER + code - HALF).expect("in range")
}

fn half_of(c: char) -> Option<u32> {
    (c as u32)
        .checked_sub(PLACEHOLDER)
        .map(|offset| HALF + offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_characters_survive_a_round_trip() {
        for json in [
            r#""a\ud83d""#,
            r#""\ude00b""#,
            r#""\ud83d\ud83d\ude00""#,
            r#""\\ud83d \n \u00e9""#,
            r#""\ud83dx\ude00""#,
        ] {
            let text: String = serde_json::from_str(&from_wire(json)).unwrap();
            let back = to_wire(serde_json::to_string(&text).unwrap());
            let expected = json.replace(r"\ud83d\ude00", "😀").replace(r"\u00e9", "é");
            assert_eq!(back, expected);
        }
    }

    #[test]
    fn whole_text_is_not_copied() {
        assert!(matches!(
            from_wire(r#"{"a":"\ud83d\ude00 \n 😀"}"#),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn cut_characters_join() {
        let first: String = serde_json::from_str(&from_wire(r#""hi \ud83d""#)).unwrap();
        let second: String = serde_json::from_str(&from_wire(r#""\ude00!""#)).unwrap();
        let mut text = first;
        push(&mut text, &second);
        assert_eq!(text, "hi 😀!");
        push(&mut text, "?");
        assert_eq!(text, "hi 😀!?");
    }

    #[test]
    fn broken_escapes_do_not_panic() {
        for json in ["\\", "\\u", "\\ud8", "\"\\é\"", "\\ud83d\\u"] {
            from_wire(json);
        }
    }
}
