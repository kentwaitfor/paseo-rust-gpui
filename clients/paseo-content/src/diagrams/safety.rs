//! Diagrams can load pictures and styles from elsewhere, so what somebody wrote for an agent could
//! send data away. Paseo doesn't draw those that try, and shows their source.

/// Whether a diagram may be drawn. What can't be told is not safe.
pub fn is_safe(source: &str) -> bool {
    !reaches_out(source) && unescaped(source).is_some_and(|source| !reaches_out(&source))
}

fn reaches_out(source: &str) -> bool {
    let source = source.to_ascii_lowercase();
    let after = |start: &'static str| {
        let starts = source.match_indices(start);
        starts.map(|(at, _)| &source[at + start.len()..])
    };
    after("@").any(|rest| rest.trim_start().starts_with('{'))
        || after("url").any(|rest| rest.trim_start().starts_with('('))
        || after("@import").any(|rest| !rest.starts_with(is_of_word))
        || source.contains("themecss")
        || source.contains("&#")
        || after("<").any(is_unknown_tag)
}

fn is_of_word(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || letter == '_'
}

/// What follows a `<`. Only line breaks and italics have nothing that could be loaded.
fn is_unknown_tag(rest: &str) -> bool {
    rest.starts_with(|first: char| first.is_ascii_lowercase() || first == '!' || first == '/')
        && !is_plain_tag(rest)
}

fn is_plain_tag(rest: &str) -> bool {
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let name = rest.strip_prefix("br").or_else(|| rest.strip_prefix('i'));
    name.is_some_and(|rest| {
        let rest = rest.trim_start();
        rest.strip_prefix('/').unwrap_or(rest).starts_with('>')
    })
}

/// The source without quotes, and with the letters that its escapes stand for. `None` if one of
/// them stands for nothing.
fn unescaped(source: &str) -> Option<String> {
    let source = replaced(source, "\\u{", |rest| {
        let end = rest.find('}').filter(|end| (1..=6).contains(end))?;
        Some((hex(&rest[..end])?, end + 1))
    })?;
    let fixed = |length: usize| move |rest: &str| Some((hex(rest.get(..length)?)?, length));
    let source = replaced(&source, "\\u", fixed(4))?;
    let source = replaced(&source, "\\x", fixed(2))?;
    Some(source.replace(['"', '\'', '`', '\\'], ""))
}

fn hex(digits: &str) -> Option<u32> {
    let is_hex = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    is_hex.then(|| u32::from_str_radix(digits, 16).ok())?
}

/// Replaces each escape. `read` tells which letter follows its start and how long that is, or
/// `None` if it is no escape.
fn replaced(
    source: &str,
    start: &str,
    read: impl Fn(&str) -> Option<(u32, usize)>,
) -> Option<String> {
    let mut replaced = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find(start) {
        let (before, escape) = rest.split_at(at);
        let digits = &escape[start.len()..];
        replaced.push_str(before);
        if let Some((letter, length)) = read(digits) {
            if letter > u32::from(char::MAX) {
                return None;
            }
            // Half a letter is none that matters here.
            replaced.push(char::from_u32(letter).unwrap_or(char::REPLACEMENT_CHARACTER));
            rest = &digits[length..];
        } else {
            replaced.push_str(start);
            rest = digits;
        }
    }
    replaced.push_str(rest);
    Some(replaced)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The cases of the original's tests.

    #[test]
    fn what_loads_something_is_not_safe() {
        for source in [
            "flowchart TD\n  A@{ img: \"https://x/y.png\" }",
            "flowchart TD\n  A@{ icon: 'pack:name' }",
            "%%{init: {\"themeCSS\": \"a { color: red }\"}}%%\ngraph TD",
            "graph TD\n A[url(http://x)]",
            "graph TD\n A[@import 'x']",
            "graph TD\n A[\"<img src=x>\"]",
            "graph TD\n A[\"<i class=x>styled</i>\"]",
            "graph TD\n A[\"&#60;img src=x&#62;\"]",
            "graph TD\n A[\"</b>\"]",
        ] {
            assert!(!is_safe(source), "{source}");
        }
    }

    #[test]
    fn no_data_of_a_shape_is_safe() {
        for source in [
            "flowchart TD\n  A@{ \"img\": \"https://x/y.png\" }",
            "flowchart TD\n  A@{ 'img': 'https://x/y.png' }",
            "flowchart TD\n  A@{ \"\\u0069mg\": \"https://x/y.png\" }",
            "flowchart TD\n  A@{ \"\\u{69}mg\": \"https://x/y.png\" }",
            "flowchart TD\n  A@{ \"\\x69mg\": \"https://x/y.png\" }",
            "flowchart TD\n  A@{ \"\\U00000069mg\": \"https://attacker/x\" }",
            "flowchart TD\n  A@{ ? img # comment\n  : \"https://attacker/x\" }",
            "flowchart TD\n  A@{ dummy: &k img\n  ? *k # comment\n  : \"https://attacker/x\" }",
            "flowchart TD\n  A@{ shape: rect }",
        ] {
            assert!(!is_safe(source), "{source}");
        }
    }

    #[test]
    fn escapes_and_quotes_hide_nothing() {
        for source in [
            r#"graph TD\n A["\u003cimg src=x>"]"#,
            r#"graph TD\n A["\u{3c}img src=x>"]"#,
            r#"graph TD\n A["\x3cimg src=x>"]"#,
            r#"graph TD\n A["u'r'l(x)"]"#,
            r#"graph TD\n A["\u{110000} disguised"]"#,
            r#"graph TD\n A["\u{FFFFFF} disguised"]"#,
        ] {
            assert!(!is_safe(source), "{source}");
        }
    }

    #[test]
    fn ordinary_diagrams_are_safe() {
        for source in [
            "flowchart TD\n  A[Start] --> B{Choice}",
            "graph TD\n A[\"line one<br>line two\"]",
            "graph TD\n A[\"line one<br/>line two\"]",
            "graph TD\n A[\"line one<BR />line two\"]",
            "graph TD\n A[\"<i>formatted</i>\"]",
            "sequenceDiagram\n  Alice->>Bob: a < b and x > y",
            "graph TD\n A[\"\\u{zz} \\u12 \\é\"]",
        ] {
            assert!(is_safe(source), "{source}");
        }
    }
}
