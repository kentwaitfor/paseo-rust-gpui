//! Finds addresses, paths of files and references to issues in text that nobody wrote as a link.

use std::ops::Range;

use super::file::is_known_extension;
use crate::characters::{at, is_space};

/// Punctuation of Chinese and Japanese, and typographic punctuation. It ends an address or a path. Letters don't.
fn is_boundary(c: char) -> bool {
    matches!(
        c,
        '\u{2018}'..='\u{2019}'
            | '\u{201c}'..='\u{201d}'
            | '\u{2026}'
            | '\u{3000}'..='\u{3003}'
            | '\u{3008}'..='\u{3011}'
            | '\u{3014}'..='\u{301f}'
            | '\u{ff01}'..='\u{ff0f}'
            | '\u{ff1a}'..='\u{ff20}'
            | '\u{ff3b}'..='\u{ff40}'
            | '\u{ff5b}'..='\u{ff65}'
    )
}

fn is_url_character(c: char) -> bool {
    !is_space(c) && !"<>()\"'`".contains(c) && !is_boundary(c)
}

/// What a part of a path ends with.
fn is_solid(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_@%+-".contains(c) || !c.is_ascii() && !is_boundary(c)
}

fn is_path_character(c: char) -> bool {
    c == '.' || is_solid(c)
}

/// Where the characters end that fit.
fn skip(text: &str, from: usize, fits: impl Fn(char) -> bool) -> usize {
    text[from..]
        .find(|c| !fits(c))
        .map_or(text.len(), |length| from + length)
}

fn next(text: &str, from: usize) -> Option<char> {
    text[from..].chars().next()
}

/// Reads an address that starts at a place. Punctuation at its end isn't part of it.
fn url_end(text: &str, start: usize, https_only: bool) -> Option<usize> {
    let rest = &text[start..];
    let scheme = ["https://", "http://"]
        .into_iter()
        .find(|scheme| rest.starts_with(scheme))?;
    if https_only && scheme != "https://" {
        return None;
    }
    let mut index = start + scheme.len();
    let mut end = None;
    while let Some(c) = next(text, index) {
        if c == '(' {
            let close = skip(text, index + 1, is_url_character);
            if at(text, close) != Some(b')') {
                break;
            }
            index = close + 1;
            end = Some(index);
        } else if is_url_character(c) {
            index += c.len_utf8();
            if !".,;:!?".contains(c) {
                end = Some(index);
            }
        } else {
            break;
        }
    }
    end
}

/// Whether nothing of a path follows, so that it can end here.
fn ends_path(text: &str, end: usize) -> bool {
    let mut rest = text[end..].chars();
    match rest.next() {
        Some('.') => !rest.next().is_some_and(is_path_character),
        Some(c) => !is_solid(c) && !matches!(c, ':' | '/' | '\\'),
        None => true,
    }
}

/// Reads the lines after a path, such as `:12` or `:12:3-14:5`.
fn lines_end(text: &str, start: usize) -> usize {
    let number = |from: usize, mark: u8| {
        if at(text, from) != Some(mark) {
            return None;
        }
        let end = skip(text, from + 1, |c| c.is_ascii_digit());
        (end > from + 1).then_some(end)
    };
    let Some(mut end) = number(start, b':') else {
        return start;
    };
    end = number(end, b':').unwrap_or(end);
    if let Some(last) = number(end, b'-') {
        end = number(last, b':').unwrap_or(last);
    }
    end
}

/// The parts of a path from a place on. There is only one way to read them, because a path can't end before a
/// character that could belong to it.
struct Parts {
    count: usize,
    /// Where the last part starts.
    last: usize,
    /// All that could belong to the last part.
    end: usize,
}

fn parts(text: &str, start: usize) -> Parts {
    let mut parts = Parts {
        count: 1,
        last: start,
        end: skip(text, start, is_path_character),
    };
    while matches!(at(text, parts.end), Some(b'/' | b'\\'))
        && text[parts.last..parts.end]
            .chars()
            .next_back()
            .is_some_and(is_solid)
    {
        let last = parts.end + 1;
        parts = Parts {
            count: parts.count + 1,
            last,
            end: skip(text, last, is_path_character),
        };
    }
    parts
}

impl Parts {
    /// Where the path ends, without the lines after it and without the end of a sentence.
    fn path_end(&self, text: &str) -> Option<usize> {
        let name = &text[self.last..self.end];
        let name = name.strip_suffix('.').unwrap_or(name);
        let end = self.last + name.len();
        (name.chars().next_back().is_some_and(is_solid) && (end < self.end || self.can_end(text)))
            .then_some(end)
    }

    fn can_end(&self, text: &str) -> bool {
        ends_path(text, lines_end(text, self.end))
    }
}

/// Reads what is before a path: `/`, `./`, `../`, `~/` or a drive.
fn root_end(text: &str, start: usize) -> Option<usize> {
    let bytes = &text.as_bytes()[start..];
    match bytes {
        [b'/', ..] => Some(1),
        [b'.' | b'~', b'/', ..] => Some(2),
        [b'.', b'.', b'/', ..] => Some(3),
        [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic() => Some(3),
        _ => None,
    }
    .map(|length| start + length)
}

/// Whether there is a letter from A to Z in what could belong to a path.
fn has_letter(text: &str, start: usize) -> bool {
    let end = skip(text, start, |c| {
        is_path_character(c) || matches!(c, '/' | '\\')
    });
    text[start..end]
        .bytes()
        .any(|byte| byte.is_ascii_alphabetic())
}

fn is_file_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(name, extension)| {
        name.chars().next_back().is_some_and(is_solid) && is_known_extension(extension)
    })
}

/// Reads a path that starts at a place. Without anything before it, it needs a known extension, a line, or at least
/// two slashes.
fn path_end(text: &str, start: usize) -> Option<usize> {
    let read = |start: usize, is_path: &dyn Fn(&Parts, usize) -> bool| {
        let parts = parts(text, start);
        let end = parts.path_end(text)?;
        is_path(&parts, end).then(|| lines_end(text, end))
    };
    let from_root = root_end(text, start).and_then(|start| {
        read(start, &|parts, _| {
            parts.count >= 2 && has_letter(text, start)
        })
    });
    from_root.or_else(|| {
        read(start, &|parts, end| {
            is_file_name(&text[parts.last..end])
                || has_letter(text, start)
                    && (parts.count >= 3 || parts.count == 2 && at(text, end) == Some(b':'))
        })
    })
}

/// Reads a file name with a Korean particle after it, as in `a.rs에서`. There is no space between them.
fn file_before_particle(text: &str, start: usize) -> Option<usize> {
    [root_end(text, start), Some(start)]
        .into_iter()
        .flatten()
        .find_map(|start| {
            let parts = parts(text, start);
            let name = &text[parts.last..parts.end];
            name.rmatch_indices('.').find_map(|(dot, _)| {
                let extension = parts.last + dot + 1;
                let end = skip(text, extension, |c| c.is_ascii_alphanumeric());
                let is_name = is_file_name(&text[parts.last..end.min(parts.end)]);
                let end = lines_end(text, end);
                (is_name && has_particle(&text[end..])).then_some(end)
            })
        })
}

#[rustfmt::skip]
const PARTICLES: [&str; 22] = [
    "에서", "에게", "한테", "으로", "부터", "까지", "처럼", "보다", "이나", "은", "는", "이", "가", "을", "를", "에",
    "로", "와", "과", "의", "도", "만",
];

/// Whether a text starts with Korean particles, up to three, or a form of "to be", and no other letters.
fn has_particle(text: &str) -> bool {
    fn goes_on(text: &str, particles: usize) -> bool {
        let is_verb = |verb| {
            text.strip_prefix(verb)
                .is_some_and(|rest| ends_path(rest, 0))
        };
        particles > 0 && ends_path(text, 0)
            || is_verb("입니다")
            || is_verb("이다")
            || particles < 3
                && PARTICLES.iter().any(|particle| {
                    text.strip_prefix(particle)
                        .is_some_and(|rest| goes_on(rest, particles + 1))
                })
    }
    goes_on(text, 0)
}

/// Reads a reference to an issue or a merge request, such as `#12` or `owner/repo#12`.
fn reference_end(text: &str, start: usize, sigils: &[char]) -> Option<usize> {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let is_name = |c: char| is_word(c) || c == '.' || c == '-';
    if text[..start]
        .chars()
        .next_back()
        .is_some_and(|c| is_name(c) || "/@#!&".contains(c))
    {
        return None;
    }
    let mut end = start;
    if !sigils.contains(&next(text, start)?) {
        end = skip(text, start, is_name);
        let mut is_repository = false;
        while end > start && at(text, end) == Some(b'/') {
            let after = skip(text, end + 1, is_name);
            if after == end + 1 {
                return None;
            }
            end = after;
            is_repository = true;
        }
        if !is_repository {
            return None;
        }
    }
    if !next(text, end).is_some_and(|c| sigils.contains(&c)) {
        return None;
    }
    let number = end + 1;
    let end = skip(text, number, |c| c.is_ascii_digit());
    let is_number = (1..=9).contains(&(end - number)) && at(text, number) != Some(b'0');
    (is_number && !next(text, end).is_some_and(is_word)).then_some(end)
}

/// What to look for in a text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finder {
    /// Only addresses that start with `https://`, and no files.
    pub is_https_only: bool,
    /// The marks that the forge puts before the numbers of issues and merge requests, such as `#`.
    pub sigils: Vec<char>,
}

impl Finder {
    /// Everything in the text that can be a link, in order.
    pub fn find(&self, text: &str) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        let mut index = 0;
        let mut last: Option<char> = None;
        while let Some(c) = next(text, index) {
            let end = url_end(text, index, self.is_https_only)
                .or_else(|| {
                    (!self.sigils.is_empty())
                        .then(|| reference_end(text, index, &self.sigils))
                        .flatten()
                })
                .or_else(|| {
                    let is_inside = last.is_some_and(|last| {
                        is_path_character(last) || matches!(last, '~' | ':' | '/' | '\\')
                    });
                    let may_start = !self.is_https_only
                        && !is_inside
                        && (is_path_character(c) || matches!(c, '/' | '~'));
                    may_start
                        .then(|| {
                            file_before_particle(text, index).or_else(|| path_end(text, index))
                        })
                        .flatten()
                });
            let end = match end {
                Some(end) => {
                    found.push(index..end);
                    end
                }
                None => index + c.len_utf8(),
            };
            last = text[..end].chars().next_back();
            index = end;
        }
        found
    }
}

/// An address for a text that came from someone else: it has to be `https://` and complete, without a user name.
pub fn https_only(url: &str) -> Option<&str> {
    let is_https = url
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
    let is_clear = !url
        .bytes()
        .any(|byte| byte <= b' ' || byte == 0x7f || byte == b'\\');
    if !is_https || !is_clear || url[8..].starts_with(['/', '?', '#']) || url.len() == 8 {
        return None;
    }
    let parsed = url::Url::parse(url).ok()?;
    let is_safe = parsed.host_str().is_some_and(|host| !host.is_empty())
        && parsed.username().is_empty()
        && parsed.password().unwrap_or_default().is_empty();
    is_safe.then_some(url)
}
