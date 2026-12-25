//! Link destinations, titles and definitions, which blocks and spans both need.

use super::text::*;

/// Where a link leads: its address and title as they stand in the source, escapes included.
#[derive(Clone, Debug, Default)]
pub struct Destination {
    pub beg: usize,
    pub end: usize,
    pub title: Vec<u8>,
}

/// A place in several lines: the contents, the line where they start and the one where they end.
struct Found {
    beg: usize,
    end: usize,
    first: usize,
    last: usize,
    after: usize,
}

fn at(text: &[u8], off: usize) -> u8 {
    text.get(off).copied().unwrap_or(0)
}

fn is_escape(text: &[u8], off: usize) -> bool {
    let next = at(text, off + 1);
    at(text, off) == b'\\'
        && off + 1 < text.len()
        && (next.is_ascii_punctuation() || is_newline(next))
}

/// Skips space with up to one line break in it.
fn skip_space(text: &[u8], lines: &[Line], line: &mut usize, mut off: usize) -> Option<usize> {
    while off < lines[*line].end && is_whitespace(text[off]) {
        off += 1;
    }
    if off >= lines[*line].end {
        *line += 1;
        off = lines.get(*line)?.beg;
    }
    Some(off)
}

/// The text from `beg` to `end`, with `between` in place of each line break.
pub fn merge_lines(text: &[u8], lines: &[Line], beg: usize, end: usize, between: u8) -> Vec<u8> {
    let mut merged = Vec::with_capacity(end - beg);
    let mut off = beg;
    for (index, line) in lines.iter().enumerate() {
        let stop = line.end.min(end);
        if off < stop {
            merged.extend(&text[off..stop]);
            off = stop;
        }
        if off >= end {
            break;
        }
        merged.push(between);
        match lines.get(index + 1) {
            Some(next) => off = next.beg,
            None => break,
        }
    }
    merged
}

fn label(text: &[u8], lines: &[Line], beg: usize) -> Option<Found> {
    if at(text, beg) != b'[' {
        return None;
    }
    let mut off = beg + 1;
    let mut contents: Option<(usize, usize, usize)> = None;
    let mut length = 0;
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            off = line.beg;
        }
        while off < line.end {
            let size = if is_escape(text, off) {
                2
            } else if text[off] == b'[' {
                return None;
            } else if text[off] == b']' {
                let (beg, first, end) = contents?;
                return Some(Found {
                    beg,
                    end,
                    first,
                    last: index,
                    after: off + 1,
                });
            } else {
                let (code, size) = decode(text, off);
                if is_unicode_whitespace(code) {
                    off += size;
                    length += 1;
                    if length > 999 {
                        return None;
                    }
                    continue;
                }
                size
            };
            let (beg, first, _) = contents.unwrap_or((off, index, 0));
            off += size;
            contents = Some((beg, first, off));
            length += 1;
            if length > 999 {
                return None;
            }
        }
        length += 1;
    }
    None
}

/// The address at `beg`, as its start, its end and where the text goes on.
fn address(text: &[u8], beg: usize, max_end: usize) -> Option<(usize, usize, usize)> {
    let escapes = |off: usize| {
        text[off] == b'\\' && off + 1 < max_end && text[off + 1].is_ascii_punctuation()
    };
    let mut off = beg;
    if at(text, beg) == b'<' {
        off += 1;
        while off < max_end {
            match text[off] {
                _ if escapes(off) => off += 2,
                b'>' => return Some((beg + 1, off, off + 1)),
                b'<' | b'\r' | b'\n' => return None,
                _ => off += 1,
            }
        }
        return None;
    }
    let mut depth = 0;
    while off < max_end {
        match text[off] {
            _ if escapes(off) => off += 1,
            c if is_whitespace(c) || is_control(c) => break,
            b'(' if depth == 32 => return None,
            b'(' => depth += 1,
            b')' if depth == 0 => break,
            b')' => depth -= 1,
            _ => {}
        }
        off += 1;
    }
    (depth == 0 && off > beg).then_some((beg, off, off))
}

fn title(text: &[u8], lines: &[Line], beg: usize) -> Option<Found> {
    let mut index = 0;
    let mut off = skip_space(text, lines, &mut index, beg)?;
    if off == beg {
        return None;
    }
    let closer = match at(text, off) {
        c @ (b'"' | b'\'') => c,
        b'(' => b')',
        _ => return None,
    };
    off += 1;
    let (first, contents) = (index, off);
    // The next line is read from where the last one ended, as in md4c.
    while index < lines.len() {
        while off < lines[index].end {
            if is_escape(text, off) {
                off += 1;
            } else if text[off] == closer {
                return Some(Found {
                    beg: contents,
                    end: off,
                    first,
                    last: index,
                    after: off + 1,
                });
            } else if closer == b')' && text[off] == b'(' {
                return None;
            }
            off += 1;
        }
        index += 1;
    }
    None
}

/// The contents of `found`, joined if they go over several lines.
fn contents(text: &[u8], lines: &[Line], found: &Found, between: u8) -> Vec<u8> {
    if found.first == found.last {
        text[found.beg..found.end].to_vec()
    } else {
        merge_lines(text, &lines[found.first..], found.beg, found.end, between)
    }
}

/// A definition such as `[label]: address "title"` at the start of `lines`.
pub struct Definition {
    pub label: Vec<u8>,
    pub destination: Destination,
    /// How many lines it takes.
    pub lines: usize,
}

pub fn definition(text: &[u8], lines: &[Line]) -> Option<Definition> {
    let label = label(text, lines, lines[0].beg)?;
    let mut index = label.last;
    let mut off = label.after;
    if off >= lines[index].end || text[off] != b':' {
        return None;
    }
    off = skip_space(text, lines, &mut index, off + 1)?;
    let (beg, end, after) = address(text, off, lines[index].end)?;
    off = after;
    let rest = &lines[index..];
    let mut words = Vec::new();
    if let Some(title) = title(text, rest, off) {
        off = title.after;
        // If more follows, it is no title. md4c goes on after it though, so a title that ends in a later line is just
        // left out, and one in the same line makes this no definition.
        if off >= rest[title.last].end {
            words = contents(text, rest, &title, b'\n');
            index += title.last;
        }
    }
    (off >= lines[index].end).then(|| Definition {
        label: contents(text, lines, &label, b' '),
        destination: Destination {
            beg,
            end,
            title: words,
        },
        lines: index + 1,
    })
}

/// The line that holds `off`, or the next one if it is between two.
pub fn line_at(lines: &[Line], off: usize) -> usize {
    lines
        .partition_point(|line| line.end < off)
        .min(lines.len() - 1)
}

/// The part of a link that follows its text, such as `(address "title")`, and where it ends.
pub fn inline_destination(text: &[u8], lines: &[Line], beg: usize) -> Option<(Destination, usize)> {
    let mut index = line_at(lines, beg);
    let mut off = beg + 1;
    while off < lines[index].end && is_whitespace(text[off]) {
        off += 1;
    }
    if off >= lines[index].end && (off >= text.len() || is_newline(text[off])) {
        index += 1;
        off = lines.get(index)?.beg;
    }
    if at(text, off) == b')' {
        return Some((
            Destination {
                beg: off,
                end: off,
                title: Vec::new(),
            },
            off + 1,
        ));
    }
    let (dest_beg, dest_end, after) = address(text, off, lines[index].end)?;
    off = after;
    let mut words = Vec::new();
    if let Some(title) = title(text, &lines[index..], off) {
        words = contents(text, &lines[index..], &title, b'\n');
        index += title.last;
        off = title.after;
    }
    off = skip_space(text, lines, &mut index, off)?;
    (at(text, off) == b')').then(|| {
        (
            Destination {
                beg: dest_beg,
                end: dest_end,
                title: words,
            },
            off + 1,
        )
    })
}
