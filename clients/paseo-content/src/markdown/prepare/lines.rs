//! What each line of a text is, found without reading the whole text.
//!
//! It is close to what a markdown reader does, but not the same. Paseo uses it to leave code alone while it looks for
//! math, and to see where a text that is still being written stops.

use crate::characters::{at, is_line_end, is_space_or_tab};

#[derive(Clone, Copy, Debug)]
pub struct LineEnd {
    /// Before the line ending.
    pub content_end: usize,
    pub next_line: usize,
}

pub fn line_end(source: &str, from: usize) -> LineEnd {
    let bytes = source.as_bytes();
    let found = bytes[from.min(bytes.len())..]
        .iter()
        .position(|&byte| is_line_end(Some(byte)));
    let Some(found) = found else {
        return LineEnd {
            content_end: source.len(),
            next_line: source.len(),
        };
    };
    let content_end = from + found;
    let is_pair = bytes[content_end] == b'\r' && at(source, content_end + 1) == Some(b'\n');
    LineEnd {
        content_end,
        next_line: content_end + if is_pair { 2 } else { 1 },
    }
}

/// How deep in quotes a line is, and where it goes on after their marks.
#[derive(Clone, Copy, Debug)]
pub struct Quotes {
    pub depth: usize,
    pub offset: usize,
}

pub fn quotes(source: &str, from: usize, limit: usize) -> Quotes {
    let bytes = &source.as_bytes()[..limit];
    let mut quotes = Quotes {
        depth: 0,
        offset: from,
    };
    while quotes.offset < limit {
        let spaces = bytes[quotes.offset..]
            .iter()
            .take(3)
            .take_while(|&&byte| byte == b' ')
            .count();
        let mark = quotes.offset + spaces;
        if bytes.get(mark) != Some(&b'>') {
            break;
        }
        quotes.depth += 1;
        let has_space = bytes
            .get(mark + 1)
            .is_some_and(|&byte| is_space_or_tab(byte));
        quotes.offset = mark + if has_space { 2 } else { 1 };
    }
    quotes
}

#[derive(Clone, Copy, Debug)]
pub struct Indent {
    pub spaces: usize,
    pub offset: usize,
}

pub fn indent(source: &str, from: usize, limit: usize) -> Indent {
    let mut indent = Indent {
        spaces: 0,
        offset: from,
    };
    while indent.offset < limit {
        match source.as_bytes()[indent.offset] {
            b' ' => indent.spaces += 1,
            b'\t' => indent.spaces += 4 - indent.spaces % 4,
            _ => break,
        }
        indent.offset += 1;
    }
    indent
}

/// Whether there are only spaces and tabs.
pub fn is_empty(source: &str, from: usize, limit: usize) -> bool {
    from >= limit
        || source.as_bytes()[from..limit]
            .iter()
            .all(|&byte| is_space_or_tab(byte))
}

pub fn is_thematic_break(line: &str) -> bool {
    let bytes = line.as_bytes();
    let Some(&mark @ (b'-' | b'*' | b'_')) = bytes.first() else {
        return false;
    };
    bytes
        .iter()
        .all(|&byte| byte == mark || is_space_or_tab(byte))
        && bytes.iter().filter(|&&byte| byte == mark).count() >= 3
}

/// Where the text of a `#` heading starts, if the line is one. The space after the marks is not counted.
pub fn heading_marks(line: &str) -> Option<usize> {
    let count = if line.starts_with('#') {
        crate::characters::run_end(line, 0)
    } else {
        0
    };
    ((1..=6).contains(&count) && at(line, count).is_none_or(is_space_or_tab)).then_some(count)
}

/// Whether the line underlines the paragraph above it as a heading.
pub fn is_underline(line: &str) -> bool {
    let Some(mark @ (b'-' | b'=')) = at(line, 0) else {
        return false;
    };
    let end = crate::characters::run_end(line, 0);
    debug_assert_eq!(at(line, end - 1), Some(mark));
    is_empty(line, end, line.len())
}

/// The mark of a list item.
#[derive(Clone, Copy, Debug)]
pub struct Marker {
    pub end: usize,
    /// How far the content of the item is indented.
    pub content_indent: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MarkerRules {
    pub allows_empty: bool,
    /// A list can only interrupt a paragraph if it counts from 1.
    pub starts_at_one: bool,
}

/// Where the mark itself ends, without the space after it.
fn marker_end(source: &str, offset: usize, limit: usize, starts_at_one: bool) -> Option<usize> {
    let bytes = &source.as_bytes()[..limit];
    match bytes[offset] {
        b'-' | b'*' if is_thematic_break(&source[offset..limit]) => None,
        b'-' | b'*' | b'+' => Some(offset + 1),
        b'0'..=b'9' => {
            let digits = bytes[offset..]
                .iter()
                .take(9)
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            let end = offset + digits;
            if !matches!(bytes.get(end), Some(b'.' | b')')) {
                return None;
            }
            let is_one = source[offset..end].parse() == Ok(1);
            (is_one || !starts_at_one).then_some(end + 1)
        }
        _ => None,
    }
}

pub fn marker(
    source: &str,
    from: usize,
    limit: usize,
    max_indent: usize,
    rules: MarkerRules,
) -> Option<Marker> {
    let Indent { spaces, offset } = indent(source, from, limit);
    if spaces > max_indent || offset >= limit {
        return None;
    }
    let after = marker_end(source, offset, limit, rules.starts_at_one)?;
    let width = spaces + after - offset;
    let mut column = width;
    let mut end = after;
    while end < limit {
        match source.as_bytes()[end] {
            b' ' => column += 1,
            b'\t' => column += 4 - column % 4,
            _ => break,
        }
        end += 1;
    }
    match column - width {
        0 if end == limit && rules.allows_empty => Some(Marker {
            end,
            content_indent: width + 1,
        }),
        0 => None,
        // The rest of so many spaces indents code in the item.
        5.. => Some(Marker {
            end: after + 1,
            content_indent: width + 1,
        }),
        spaces => Some(Marker {
            end,
            content_indent: width + spaces,
        }),
    }
}

/// The marks around code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fence {
    pub mark: u8,
    pub length: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Opener<'s> {
    pub fence: Fence,
    pub offset: usize,
    pub indent: usize,
    pub info: &'s str,
}

pub fn opener(source: &str, from: usize, limit: usize, max_indent: usize) -> Option<Opener<'_>> {
    let Indent { spaces, offset } = indent(source, from, limit);
    if spaces > max_indent || offset >= limit {
        return None;
    }
    let mark @ (b'`' | b'~') = source.as_bytes()[offset] else {
        return None;
    };
    let end = crate::characters::run_end(&source[..limit], offset);
    let info = &source[end..limit];
    if end - offset < 3 || mark == b'`' && info.contains('`') {
        return None;
    }
    Some(Opener {
        fence: Fence {
            mark,
            length: end - offset,
        },
        offset,
        indent: spaces,
        info,
    })
}

pub fn closes(source: &str, from: usize, limit: usize, max_indent: usize, fence: Fence) -> bool {
    let Indent { spaces, offset } = indent(source, from, limit);
    if spaces > max_indent || offset >= limit || source.as_bytes()[offset] != fence.mark {
        return false;
    }
    let end = crate::characters::run_end(&source[..limit], offset);
    end - offset >= fence.length && is_empty(source, end, limit)
}

/// Whether a line is outside of the quote or list in which code started, which ends the code.
pub fn leaves(
    source: &str,
    quotes: Quotes,
    limit: usize,
    open_depth: usize,
    min_indent: usize,
) -> bool {
    quotes.depth < open_depth
        || min_indent > 0
            && quotes.depth == open_depth
            && !is_empty(source, quotes.offset, limit)
            && indent(source, quotes.offset, limit).spaces < min_indent
}

/// A line that starts code with marks around it.
#[derive(Clone, Copy, Debug)]
pub struct FenceLine<'s> {
    pub quotes: Quotes,
    pub fence: Fence,
    pub info: &'s str,
    pub max_close_indent: usize,
    /// How much of the indentation of the lines in it doesn't belong to them.
    pub content_indent: usize,
    pub is_in_list: bool,
    pub min_indent: usize,
    /// What is before the marks.
    pub prefix: &'s str,
    /// The part of the prefix that belongs to quotes.
    pub quote_prefix: &'s str,
}

impl FenceLine<'_> {
    /// What is before the other lines of the code.
    pub fn continuation_prefix(&self) -> String {
        format!("{}{}", self.quote_prefix, " ".repeat(self.content_indent))
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Line<'s> {
    Blank,
    IndentedCode,
    Fence(FenceLine<'s>),
    Text { container_indent: usize },
}

/// Goes through the lines of a text.
#[derive(Clone, Debug, Default)]
pub struct Lines {
    /// How far the items around the line are indented.
    items: Vec<usize>,
    item_depth: usize,
    pub is_in_paragraph: bool,
    last_depth: usize,
    /// How deep in quotes the indented code is, and its indentation.
    code: Option<(usize, usize)>,
    /// How deep in quotes the last line was.
    pub quote_depth: usize,
}

impl Lines {
    pub fn next<'s>(&mut self, source: &'s str, start: usize, limit: usize) -> Line<'s> {
        let quotes = quotes(source, start, limit);
        let Quotes {
            depth,
            offset: after_quotes,
        } = quotes;
        self.quote_depth = depth;
        if is_empty(source, after_quotes, limit) {
            self.is_in_paragraph = false;
            self.leave_deeper_lists(depth);
            self.code = self.code.filter(|&(code_depth, _)| depth >= code_depth);
            return Line::Blank;
        }
        if depth > self.last_depth {
            self.is_in_paragraph = false;
            self.code = None;
        }
        self.last_depth = depth;

        let spaces = indent(source, after_quotes, limit).spaces;
        self.code = self
            .code
            .filter(|&(code_depth, min)| depth == code_depth && spaces >= min);
        if self.code.is_some() {
            return Line::IndentedCode;
        }
        let base = self.enter_list(depth, spaces);
        if !self.is_in_paragraph && spaces >= base + 4 {
            self.code = Some((depth, base + 4));
            return Line::IndentedCode;
        }

        let (cursor, container_indent) =
            self.read_markers(source, after_quotes, limit, depth, base);
        let has_marker = cursor != after_quotes;
        if has_marker {
            self.is_in_paragraph = false;
            let after = indent(source, cursor, limit);
            if after.offset < limit && after.spaces >= 4 {
                self.code = Some((depth, container_indent + 4));
                return Line::IndentedCode;
            }
            if after.offset >= limit {
                return Line::Text { container_indent };
            }
        }

        let max_indent = if has_marker { 3 } else { container_indent + 3 };
        if let Some(opener) = opener(source, cursor, limit, max_indent) {
            self.is_in_paragraph = false;
            let is_in_list = depth == self.item_depth && !self.items.is_empty();
            return Line::Fence(FenceLine {
                quotes,
                fence: opener.fence,
                info: opener.info,
                max_close_indent: container_indent + 3,
                content_indent: opener.indent + if has_marker { container_indent } else { 0 },
                is_in_list,
                min_indent: if is_in_list { container_indent } else { 0 },
                prefix: &source[start..opener.offset],
                quote_prefix: &source[start..after_quotes],
            });
        }

        let Indent { spaces, offset } = indent(source, cursor, limit);
        // It can be less than the list needs.
        let is_near = has_marker && spaces <= 3 || !has_marker && spaces <= container_indent + 3;
        let line = &source[offset..limit];
        let ends_paragraph = is_near
            && (heading_marks(line).is_some()
                || is_thematic_break(line)
                || self.is_in_paragraph && !has_marker && is_underline(line));
        self.is_in_paragraph = !ends_paragraph;
        Line::Text { container_indent }
    }

    fn leave_deeper_lists(&mut self, depth: usize) {
        if depth < self.item_depth {
            self.items.clear();
            self.item_depth = depth;
        }
    }

    /// Leaves the lists that a line is not in. Gives the indentation of the item that it is in.
    fn enter_list(&mut self, depth: usize, spaces: usize) -> usize {
        self.leave_deeper_lists(depth);
        if depth != self.item_depth {
            return 0;
        }
        while self.items.pop_if(|item| spaces < *item).is_some() {}
        self.items.last().copied().unwrap_or(0)
    }

    /// Reads the marks of all items that start on the line.
    fn read_markers(
        &mut self,
        source: &str,
        after_quotes: usize,
        limit: usize,
        depth: usize,
        base: usize,
    ) -> (usize, usize) {
        let mut cursor = after_quotes;
        let mut container = base;
        let mut max_indent = base + 3;
        let mut rules = MarkerRules {
            allows_empty: !self.is_in_paragraph,
            starts_at_one: self.is_in_paragraph,
        };
        while let Some(marker) = marker(source, cursor, limit, max_indent, rules) {
            let before = if cursor == after_quotes { 0 } else { container };
            container = before + marker.content_indent;
            self.items.push(container);
            self.item_depth = depth;
            cursor = marker.end;
            max_indent = 3;
            rules = MarkerRules {
                allows_empty: true,
                starts_at_one: false,
            };
        }
        (cursor, container)
    }
}
