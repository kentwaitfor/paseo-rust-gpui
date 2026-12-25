//! Pictures that people added to a comment. Their addresses only work for somebody who is signed in on the web, but
//! GitHub's own page of the comment has others that work for everyone for a while.

use std::ops::Range;

use url::Url;

const SHOWN_AT: [&str; 2] = [
    "camo.githubusercontent.com",
    "private-user-images.githubusercontent.com",
];

/// A comment with the addresses that work. `page` is the same comment as GitHub shows it. Nothing changes unless each
/// picture has such an address.
pub fn with_pictures(comment: String, page: &str) -> String {
    let mut own = tags(&comment);
    own.extend(links(&comment));
    own.sort_by_key(|(_, place)| place.start);
    let shown = tags(page);
    let fit = |((own, _), (shown, _)): (&Found, &Found)| is_added(own) && is_shown(shown);
    if own.is_empty() || own.len() != shown.len() || !own.iter().zip(&shown).all(fit) {
        return comment;
    }
    let mut result = String::new();
    let mut from = 0;
    for ((_, place), (address, _)) in own.iter().zip(&shown) {
        result.push_str(comment.get(from..place.start).unwrap_or_default());
        result.push_str(address);
        from = place.end;
    }
    result.push_str(&comment[from..]);
    result
}

fn is_added(address: &str) -> bool {
    let is_there = |url: Url| {
        let path = url.path().starts_with("/user-attachments/assets/");
        url.scheme() == "https" && url.host_str() == Some("github.com") && path
    };
    Url::parse(address).is_ok_and(is_there)
}

fn is_shown(address: &str) -> bool {
    let is_there = |url: Url| {
        let host = url.host_str().unwrap_or_default();
        url.scheme() == "https" && SHOWN_AT.contains(&host)
    };
    Url::parse(address).is_ok_and(is_there)
}

/// The address of a picture, and where it is in the text.
type Found = (String, Range<usize>);

/// The pictures in tags, as in `<img src="address">`.
fn tags(text: &str) -> Vec<Found> {
    let mut found = vec![];
    let mut from = 0;
    while let Some(start) = find_without_case(text, "<img", from) {
        let Some((value, end)) = tag(text, start) else {
            from = start + 1;
            continue;
        };
        from = end;
        let value = &text[value];
        if !value.is_empty() {
            found.push((plain(value), first_in(text, start..end, value)));
        }
    }
    found
}

/// Reads the tag at `start`. Returns where its last `src` is, and its end.
fn tag(text: &str, start: usize) -> Option<(Range<usize>, usize)> {
    let inside = start + "<img".len();
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    if text.as_bytes().get(inside).copied().is_some_and(is_word) {
        return None;
    }
    let closed = inside + text[inside..].find('>')?;
    let mut names: Vec<usize> = vec![];
    let mut from = inside;
    while let Some(name) = find_without_case(text, "src", from).filter(|name| *name < closed) {
        from = name + 1;
        if !is_word(text.as_bytes()[name - 1]) {
            names.push(name);
        }
    }
    names.into_iter().rev().find_map(|name| {
        let rest = &text[name + "src".len()..];
        let rest = rest.trim_start_matches(is_space).strip_prefix('=')?;
        let rest = rest.trim_start_matches(is_space);
        let quote = rest
            .chars()
            .next()
            .filter(|one| matches!(one, '"' | '\''))?;
        let value = &rest[1..];
        let length = value.find(quote)?;
        let ends_line = |one: char| matches!(one, '\n' | '\r' | '\u{2028}' | '\u{2029}');
        if value[..length].contains(ends_line) {
            return None;
        }
        let first = text.len() - value.len();
        let behind = first + length + 1;
        let end = behind + text[behind..].find('>')? + 1;
        Some((first..first + length, end))
    })
}

/// The pictures in Markdown, as in `![name](address "title")`.
fn links(text: &str) -> Vec<Found> {
    let mut found = vec![];
    let mut from = 0;
    while let Some(start) = text[from..].find("![").map(|start| from + start) {
        let Some((value, end)) = link(text, start) else {
            from = start + 1;
            continue;
        };
        from = end;
        found.push((value.to_owned(), first_in(text, start..end, value)));
    }
    found
}

/// Reads the picture at `start`. Returns its address and its end.
fn link(text: &str, start: usize) -> Option<(&str, usize)> {
    let name = &text[start + 2..];
    let rest = name[name.find(']')? + 1..].strip_prefix('(')?;
    let rest = rest.trim_start_matches(is_space);
    let length = rest.find(|one| is_space(one) || one == ')')?;
    let (address, rest) = rest.split_at(length);
    let (title, behind) = rest.split_once(')')?;
    let title = title.trim_matches(is_space);
    let is_quoted =
        title.len() > 1 && title.starts_with(['"', '\'']) && title.ends_with(['"', '\'']);
    let is_whole = !address.is_empty() && (title.is_empty() || is_quoted);
    is_whole.then_some((address, text.len() - behind.len()))
}

/// Where a value is first in a part of a text. As in Paseo, that can be in another place than the one it was read from.
fn first_in(text: &str, part: Range<usize>, value: &str) -> Range<usize> {
    let start = part.start + text[part.clone()].find(value).unwrap_or_default();
    start..start + value.len()
}

fn find_without_case(text: &str, words: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes().get(from..)?;
    let mut parts = bytes.windows(words.len());
    let place = parts.position(|part| part.eq_ignore_ascii_case(words.as_bytes()))?;
    Some(from + place)
}

/// What JavaScript takes for a space.
fn is_space(letter: char) -> bool {
    letter == '\u{feff}' || (letter.is_whitespace() && letter != '\u{85}')
}

fn plain(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAFE: &str = "https://private-user-images.githubusercontent.com/1/a.png?jwt=x&expires=1";
    const PAGE: &str = "<p><IMG alt='a' src = 'https://private-user-images.githubusercontent.com/1/a.png?jwt=x&amp;expires=1'/></p>";

    #[test]
    fn attachments_get_the_address_that_github_shows() {
        let raw = "https://github.com/user-attachments/assets/a";
        for (before, after) in [
            ("![a](", ")"),
            ("![a]( ", " \"title\")"),
            ("<img src=\"", "\" />"),
        ] {
            let body = format!("one {before}{raw}{after} two");
            let expected = format!("one {before}{SAFE}{after} two");
            assert_eq!(with_pictures(body, PAGE), expected);
        }
    }

    #[test]
    fn other_pictures_stay() {
        for body in [
            "![a](https://example.com/a.png)",
            "[a](https://github.com/user-attachments/assets/a)",
            "<image src='https://github.com/user-attachments/assets/a'>",
        ] {
            assert_eq!(with_pictures(body.into(), PAGE), body);
        }
        let body = "![a](https://github.com/user-attachments/assets/a)";
        assert_eq!(with_pictures(body.into(), "<p>nothing</p>"), body);
    }
}
