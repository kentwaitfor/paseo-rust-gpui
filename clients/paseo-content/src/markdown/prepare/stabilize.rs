//! Changes the end of a text that is still being written, so that it looks from the first character as it will in the
//! end. For example, it closes a `**` that is still open, and leaves out a `#` that nothing follows yet.

use std::{borrow::Cow, collections::HashMap};

use super::{
    lines::{
        Fence, Indent, MarkerRules, Quotes, closes, heading_marks, indent, is_empty,
        is_thematic_break, is_underline, leaves, line_end, marker, opener, quotes,
    },
    math::{
        bracket_math_end, display_end, inline_end, is_alignment, is_unfinished_inline,
        parenthesis_end, scheme_end,
    },
};
use crate::{
    characters::{
        at, find, has_line_end, is_alphanumeric, is_blank, is_punctuation, is_space, run_end, trim,
    },
    markdown::{Admonition, syntax},
};

/// The address of a link whose own address isn't complete.
pub const PENDING_LINK: &str = "paseo-pending-link:";

/// Changes one text again and again while it grows.
#[derive(Clone, Debug, Default)]
pub struct Stabilizer {
    /// The complete lines that were already looked at.
    scanned: String,
    blocks: Blocks,
}

impl Stabilizer {
    pub fn stabilize<'t>(&mut self, source: &'t str) -> Cow<'t, str> {
        let complete = source.rfind(['\n', '\r']).map_or(0, |end| end + 1);
        if !source[..complete].starts_with(&self.scanned) {
            *self = Self::default();
        }
        let mut start = self.scanned.len();
        while start < complete {
            let line = line_end(source, start);
            self.blocks
                .step(&source[start..line.content_end], start, false);
            start = line.next_line;
        }
        self.scanned.push_str(&source[self.scanned.len()..complete]);
        let mut blocks = self.blocks.clone();
        if complete < source.len() {
            blocks.step(&source[complete..], complete, true);
        }
        stabilize(source, &blocks)
    }
}

/// Code or math that isn't closed yet.
#[derive(Clone, Copy, Debug)]
enum Open {
    Code {
        fence: Fence,
        start: usize,
        last_line: usize,
        quote_depth: usize,
        max_close_indent: usize,
        min_indent: usize,
        has_content: bool,
    },
    Math {
        mark: MathMark,
        /// What to leave out as long as there is nothing in it.
        start: usize,
        quote_depth: usize,
        has_content: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MathMark {
    Dollars,
    Bracket,
}

impl MathMark {
    /// Where the math ends, if it does so on the line.
    fn close(self, line: &str, from: usize) -> Option<usize> {
        let mut index = from;
        loop {
            let next = at(line, index + 1);
            match (self, at(line, index)?) {
                (Self::Bracket, b'\\') if next == Some(b']') => return Some(index + 2),
                (_, b'\\') if next.is_some() => index += 2,
                (Self::Dollars, b'$') if next == Some(b'$') => {
                    let end = run_end(line, index);
                    if end - index == 2 {
                        return Some(end);
                    }
                    index = end;
                }
                _ => index += 1,
            }
        }
    }

    /// The text without the first half of the mark that would close it.
    fn without_half(self, text: &str) -> &str {
        let half = match self {
            Self::Dollars => text
                .strip_suffix('$')
                .filter(|rest| !rest.ends_with('$') && !ends_with_escape(rest)),
            Self::Bracket => text.strip_suffix('\\').filter(|_| ends_with_escape(text)),
        };
        half.unwrap_or(text)
    }
}

/// Whether the last backslash belongs to the next character.
fn ends_with_escape(text: &str) -> bool {
    (text.len() - text.trim_end_matches('\\').len()) % 2 == 1
}

fn is_line_empty(line: &str) -> bool {
    is_empty(line, 0, line.len())
}

/// What the lines so far have opened.
#[derive(Clone, Debug, Default)]
struct Blocks {
    open: Option<Open>,
    item_indent: usize,
    item_depth: usize,
    /// The last line that closed code or math.
    last_closed: Option<usize>,
}

impl Blocks {
    /// Goes on with the next line. The last one of a text may be incomplete.
    fn step(&mut self, line: &str, start: usize, is_partial: bool) {
        let quotes = quotes(line, 0, line.len());
        if self.step_open(line, quotes, start, is_partial) {
            return;
        }
        let Quotes { depth, offset } = quotes;
        if depth < self.item_depth {
            self.item_indent = 0;
            self.item_depth = depth;
        }
        if is_empty(line, offset, line.len()) {
            return;
        }

        if depth == self.item_depth && indent(line, offset, line.len()).spaces < self.item_indent {
            self.item_indent = 0;
        }
        let mut container = if depth == self.item_depth {
            self.item_indent
        } else {
            0
        };
        let mut max_indent = container + 3;
        let mut cursor = offset;
        while let Some(marker) =
            marker(line, cursor, line.len(), max_indent, MarkerRules::default())
        {
            container = marker.content_indent + if cursor == offset { 0 } else { container };
            self.item_indent = container;
            self.item_depth = depth;
            cursor = marker.end;
            max_indent = 3;
        }
        match opener(line, cursor, line.len(), max_indent) {
            Some(opener) => {
                self.open = Some(Open::Code {
                    fence: opener.fence,
                    start,
                    last_line: start,
                    quote_depth: depth,
                    max_close_indent: container + 3,
                    min_indent: container,
                    has_content: false,
                });
            }
            None => self.find_math(line, offset, start, depth, is_partial),
        }
    }

    /// Goes on with what is open. Gives whether the line belongs to it.
    fn step_open(&mut self, line: &str, quotes: Quotes, start: usize, is_partial: bool) -> bool {
        let Quotes { depth, offset } = quotes;
        match &mut self.open {
            None => false,
            Some(Open::Code {
                fence,
                last_line,
                quote_depth,
                max_close_indent,
                min_indent,
                has_content,
                ..
            }) => {
                if leaves(line, quotes, line.len(), *quote_depth, *min_indent) {
                    self.last_closed = Some(*last_line);
                    self.open = None;
                    return false;
                }
                if closes(line, offset, line.len(), *max_close_indent, *fence) {
                    self.last_closed = Some(start);
                    self.open = None;
                    return true;
                }
                *last_line = start;
                let is_closing = is_partial
                    && depth == *quote_depth
                    && starts_to_close(line, offset, *max_close_indent, *fence);
                *has_content |= !is_closing && !is_empty(line, offset, line.len());
                true
            }
            Some(Open::Math { quote_depth, .. }) if depth < *quote_depth => {
                self.open = None;
                false
            }
            Some(Open::Math {
                mark, has_content, ..
            }) => {
                if let Some(end) = mark.close(line, offset) {
                    self.open = None;
                    self.last_closed = Some(start);
                    self.find_math(line, end, start, depth, is_partial);
                    return true;
                }
                let rest = &line[offset..];
                *has_content |= !is_line_empty(if is_partial {
                    mark.without_half(rest)
                } else {
                    rest
                });
                true
            }
        }
    }

    /// Looks for math that starts on the line and doesn't end on it.
    fn find_math(
        &mut self,
        line: &str,
        from: usize,
        line_start: usize,
        quote_depth: usize,
        is_partial: bool,
    ) {
        let mut index = from;
        while let Some(byte) = at(line, index) {
            let next = at(line, index + 1);
            let mark = match byte {
                b'\\' if next == Some(b'[') => MathMark::Bracket,
                b'\\' => {
                    index += if is_punctuation(next) { 2 } else { 1 };
                    continue;
                }
                b'`' => {
                    let end = run_end(line, index);
                    let length = end - index;
                    index = code_close(line, end, length).map_or(end, |close| close + length);
                    continue;
                }
                b'$' => {
                    let end = run_end(line, index);
                    if end - index != 2 {
                        index = end;
                        continue;
                    }
                    MathMark::Dollars
                }
                _ => {
                    index += 1;
                    continue;
                }
            };
            if let Some(end) = mark.close(line, index + 2) {
                index = end;
                continue;
            }
            let rest = &line[index + 2..];
            let rest = if is_partial && mark == MathMark::Bracket {
                mark.without_half(rest)
            } else {
                rest
            };
            let is_first = is_empty(line, from, index);
            self.open = Some(Open::Math {
                mark,
                start: if is_first {
                    line_start
                } else {
                    line_start + index
                },
                quote_depth,
                has_content: !is_line_empty(rest),
            });
            return;
        }
    }
}

/// Whether the line could still become the one that closes the code.
fn starts_to_close(line: &str, from: usize, max_indent: usize, fence: Fence) -> bool {
    let Indent { spaces, offset } = indent(line, from, line.len());
    let marks = &line[offset..];
    spaces <= max_indent
        && !marks.is_empty()
        && marks.len() < fence.length
        && marks.bytes().all(|byte| byte == fence.mark)
}

/// Where the next run of so many backticks starts.
fn code_close(source: &str, from: usize, length: usize) -> Option<usize> {
    let mut index = from;
    loop {
        index += source[index..].find('`')?;
        let end = run_end(source, index);
        if end - index == length {
            return Some(index);
        }
        index = end;
    }
}

/// A line without its line ending.
#[derive(Clone, Copy, Debug)]
struct Line<'s> {
    start: usize,
    text: &'s str,
    quotes: Quotes,
}

impl<'s> Line<'s> {
    /// The line that ends right before a place.
    fn before(source: &'s str, end: usize) -> Option<Self> {
        if end == 0 {
            return None;
        }
        let text = &source[..end];
        let text = match text.strip_suffix('\n') {
            Some(text) => text.strip_suffix('\r').unwrap_or(text),
            None => text.strip_suffix('\r').unwrap_or(text),
        };
        let start = text.rfind(['\n', '\r']).map_or(0, |end| end + 1);
        let text = &text[start..];
        Some(Self {
            start,
            text,
            quotes: quotes(text, 0, text.len()),
        })
    }

    /// The text in the quotes.
    fn rest(&self) -> &'s str {
        &self.text[self.quotes.offset..]
    }

    /// How far the text in the quotes is indented, and the text.
    fn content(&self) -> (usize, &'s str) {
        let Indent { spaces, offset } = indent(self.text, self.quotes.offset, self.text.len());
        (spaces, &self.text[offset..])
    }

    fn is_empty(&self) -> bool {
        is_line_empty(self.rest())
    }
}

fn stabilize<'s>(source: &'s str, blocks: &Blocks) -> Cow<'s, str> {
    let Some(last) = Line::before(source, source.len()) else {
        return source.into();
    };
    let ends_line = source.ends_with(['\n', '\r']);
    if let Some(open) = blocks.open {
        return stabilize_open(source, open, last, ends_line).into();
    }
    if let Some(stable) =
        stabilize_table(source, last, ends_line).or_else(|| without_admonition(source, last))
    {
        return stable.into();
    }
    let stable = without_marker(source, blocks.last_closed);
    if stable.len() < source.len() {
        return stable.into();
    }
    match Inline::read(source, blocks.last_closed).close() {
        // The mark of an empty heading or item can be left now.
        Some(stable) => {
            let length = without_marker(&stable, blocks.last_closed).len();
            let mut stable = stable;
            stable.truncate(length);
            stable.into()
        }
        None => source.into(),
    }
}

fn stabilize_open<'s>(source: &'s str, open: Open, last: Line, ends_line: bool) -> &'s str {
    match open {
        Open::Code {
            start,
            has_content: false,
            ..
        }
        | Open::Math {
            start,
            has_content: false,
            ..
        } => &source[..start],
        _ if ends_line => source,
        Open::Code {
            quote_depth,
            max_close_indent,
            fence,
            ..
        } => {
            let Quotes { depth, offset } = last.quotes;
            let is_closing = depth == quote_depth
                && (starts_to_close(last.text, offset, max_close_indent, fence)
                    || quote_depth > 0 && last.is_empty());
            if is_closing {
                &source[..last.start]
            } else {
                source
            }
        }
        Open::Math { mark, .. } => mark.without_half(source),
    }
}

struct Row<'s> {
    cells: Vec<&'s str>,
    /// The row has a `|` at its end.
    is_closed: bool,
}

impl<'s> Row<'s> {
    fn new(row: &'s str) -> Self {
        let row = trim(row);
        let mut cells = Vec::new();
        let mut start = 0;
        let mut index = 0;
        while let Some(byte) = at(row, index) {
            match byte {
                b'\\' => index += 1,
                b'|' => {
                    cells.push(&row[start..index]);
                    start = index + 1;
                }
                _ => {}
            }
            index += 1;
        }
        let is_closed = start > 0 && start == row.len();
        if !is_closed {
            cells.push(&row[start..]);
        }
        if row.starts_with('|') && !cells.is_empty() {
            cells.remove(0);
        }
        Self { cells, is_closed }
    }
}

/// Leaves out the header of a table until the line under it is there, and each row until it is complete.
fn stabilize_table<'s>(source: &'s str, last: Line<'s>, ends_line: bool) -> Option<&'s str> {
    let is_row = |line: &Line| {
        let (spaces, text) = line.content();
        line.quotes.depth == last.quotes.depth && spaces <= 3 && text.starts_with('|')
    };
    let mut lines = Vec::new();
    let mut end = source.len();
    while let Some(line) = Line::before(source, end).filter(is_row) {
        lines.push(line);
        end = line.start;
    }
    lines.reverse();
    let (&first, others) = lines.split_first()?;
    let Some((separator, rows)) = others.split_first() else {
        return Some(&source[..first.start]);
    };

    let header = Row::new(first.rest());
    let separator = trim(separator.rest());
    if !separator.bytes().all(|byte| b" \t|:-".contains(&byte)) {
        return None;
    }
    let separator = Row::new(separator);
    let is_valid = !header.cells.is_empty()
        && separator.cells.len() >= header.cells.len()
        && separator.cells.iter().all(|cell| is_alignment(cell));
    let Some(row) = rows.last() else {
        let is_complete = is_valid && (ends_line || !header.is_closed || separator.is_closed);
        return Some(if is_complete {
            source
        } else {
            &source[..first.start]
        });
    };
    if !is_valid {
        return None;
    }
    let cells = Row::new(row.rest());
    let is_complete =
        ends_line || header.is_closed && cells.is_closed && cells.cells.len() >= header.cells.len();
    Some(if is_complete {
        source
    } else {
        &source[..row.start]
    })
}

/// Whether a quote could still become an admonition, or is one without a text.
fn starts_admonition(text: &str) -> bool {
    let text = text.trim_end_matches(is_space);
    let Some(name) = text.strip_prefix("[!") else {
        return text == "[";
    };
    let is_closed = name.ends_with(']');
    let name = name
        .strip_suffix(']')
        .unwrap_or(name)
        .to_uppercase()
        .to_ascii_lowercase();
    Admonition::ALL.iter().any(|kind| {
        if is_closed {
            kind.name() == name
        } else {
            kind.name().starts_with(&name)
        }
    })
}

fn without_admonition<'s>(source: &'s str, last: Line<'s>) -> Option<&'s str> {
    if last.quotes.depth == 0 {
        return None;
    }
    let mut first = last;
    let mut has_text = !last.is_empty();
    while let Some(line) = Line::before(source, first.start) {
        if line.quotes.depth < last.quotes.depth {
            break;
        }
        if !line.is_empty() {
            if has_text {
                return None;
            }
            has_text = true;
        }
        first = line;
    }
    starts_admonition(first.rest().trim_start_matches(is_space)).then(|| &source[..first.start])
}

/// Whether a line of `-` or `=` after this one would make it a heading.
fn can_be_heading(line: Line, quote_depth: usize, last_closed: Option<usize>) -> bool {
    let (spaces, text) = line.content();
    Some(line.start) != last_closed
        && line.quotes.depth == quote_depth
        && !text.is_empty()
        && spaces <= 3
        && heading_marks(text).is_none()
        && !is_thematic_break(text)
}

/// The marks of list items at the start of a line.
struct Markers {
    end: usize,
    /// The last one, or none if there is no item.
    last: Option<u8>,
}

fn markers(line: &str, from: usize) -> Markers {
    let mut markers = Markers {
        end: from,
        last: None,
    };
    while let Some(marker) = marker(
        line,
        markers.end,
        line.len(),
        usize::MAX,
        MarkerRules::default(),
    ) {
        markers.last = at(line, indent(line, markers.end, line.len()).offset);
        markers.end = marker.end;
    }
    markers
}

/// Whether a line is only a mark that needs something after it.
fn is_only_marker(rest: &str) -> bool {
    let Indent { spaces, offset } = indent(rest, 0, rest.len());
    let text = rest[offset..].trim_end_matches([' ', '\t']);
    let has_space = text.len() < rest.len() - offset;
    let Some(first) = at(text, 0) else {
        return false;
    };
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let is_item = matches!(text, "-" | "*" | "+")
        || (1..=4).contains(&digits)
            && (matches!(&text[digits..], "." | ")") || !has_space && text.len() == digits);
    if is_item || spaces > 3 {
        return is_item;
    }
    let is_run = run_end(text, 0) == text.len();
    match first {
        b'#' => is_run && text.len() <= 6,
        b'`' | b'~' => is_run && text.len() <= 2 && !has_space,
        b'*' | b'_' if is_run && text.len() >= 3 => true,
        b'-' | b'*' | b'_' => {
            text.bytes()
                .all(|byte| byte == first || matches!(byte, b' ' | b'\t'))
                && (2..=3).contains(&text.bytes().filter(|&byte| byte == first).count())
        }
        _ => false,
    }
}

/// Whether it is the start of the box of a task, `[ ] `.
fn is_only_box(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('[') else {
        return false;
    };
    let Some(rest) = rest.strip_prefix([' ', 'x', 'X']) else {
        return rest.is_empty();
    };
    rest.is_empty() || rest.strip_prefix(']').is_some_and(is_line_empty)
}

/// Whether it starts a definition, `[label]: `.
fn is_definition(text: &str) -> bool {
    text.strip_prefix('[')
        .and_then(|text| text.split_once(']'))
        .is_some_and(|(label, rest)| !label.is_empty() && rest.starts_with(':'))
}

/// Leaves out the last line if it only has the mark of a block.
fn without_marker(source: &str, last_closed: Option<usize>) -> &str {
    let Some(last) = Line::before(source, source.len()) else {
        return source;
    };
    let previous = Line::before(source, last.start);
    let without = &source[..last.start];
    let depth = last.quotes.depth;
    if depth > previous.map_or(0, |line| line.quotes.depth) && last.is_empty() {
        return without;
    }
    if source.ends_with(['\n', '\r']) {
        return source;
    }
    let (spaces, text) = last.content();
    let underlines = || {
        is_underline(text) && previous.is_some_and(|line| can_be_heading(line, depth, last_closed))
    };
    if spaces <= 3 && (underlines() || is_definition(text)) {
        return without;
    }
    let markers = markers(last.text, last.quotes.offset);
    let rest = &last.text[markers.end..];
    let is_incomplete = markers.last.is_some() && is_line_empty(rest)
        || matches!(markers.last, Some(b'-' | b'*' | b'+')) && is_only_box(rest)
        || is_only_marker(rest);
    if is_incomplete { without } else { source }
}

#[derive(Clone, Copy, Debug)]
enum Mark {
    /// `*`, `_` or `~`
    Emphasis {
        mark: u8,
        count: usize,
        start: usize,
        content: usize,
    },
    Link(OpenLink),
}

#[derive(Clone, Copy, Debug)]
struct OpenLink {
    is_image: bool,
    start: usize,
    label: usize,
    label_end: Option<usize>,
    /// The start of the address is there.
    has_target: bool,
}

/// What the text ends in, other than emphasis and links.
#[derive(Clone, Copy, Debug)]
enum Unfinished {
    Code {
        start: usize,
        content: usize,
    },
    /// Is left out: a tag, math, or a backslash.
    Rest {
        start: usize,
    },
}

/// The last paragraph, heading or item of a text.
struct Inline<'s> {
    source: &'s str,
    start: usize,
    /// Where the text of each line starts, by the start of the line.
    lines: HashMap<usize, usize>,
    open: Vec<Mark>,
    unfinished: Option<Unfinished>,
}

impl<'s> Inline<'s> {
    fn read(source: &'s str, last_closed: Option<usize>) -> Self {
        let mut inline = Self {
            source,
            start: source.len(),
            lines: HashMap::new(),
            open: Vec::new(),
            unfinished: None,
        };
        inline.find_start(last_closed);
        let mut index = Some(inline.start);
        while let Some(place) = index.filter(|&place| place < source.len()) {
            index = inline.step(place);
        }
        inline
    }

    fn find_start(&mut self, last_closed: Option<usize>) {
        let mut end = self.source.len();
        let mut quote_depth = None;
        while let Some(line) = Line::before(self.source, end) {
            let is_last = quote_depth.is_none();
            let depth = *quote_depth.get_or_insert(line.quotes.depth);
            if Some(line.start) == last_closed || line.quotes.depth != depth || line.is_empty() {
                return;
            }
            let (spaces, text) = line.content();
            let heading = heading_marks(text).filter(|&marks| spaces <= 3 && marks < text.len());
            if let Some(marks) = heading {
                if is_last {
                    let text = text[marks..].trim_start_matches([' ', '\t']);
                    self.add_line(line, line.text.len() - text.len());
                }
                return;
            }
            if spaces <= 3 && (is_thematic_break(text) || text.starts_with('|')) {
                return;
            }
            let markers = markers(line.text, line.quotes.offset);
            if markers.last.is_some() {
                let rest = &line.text[markers.end..];
                let after_box = rest
                    .strip_prefix('[')
                    .and_then(|rest| rest.strip_prefix([' ', 'x', 'X']))
                    .and_then(|rest| rest.strip_prefix(']'))
                    .filter(|rest| rest.starts_with([' ', '\t']))
                    .map(|rest| rest.trim_start_matches([' ', '\t']));
                self.add_line(line, line.text.len() - after_box.unwrap_or(rest).len());
                return;
            }
            self.add_line(line, line.quotes.offset);
            end = line.start;
        }
    }

    fn add_line(&mut self, line: Line, offset: usize) {
        self.start = line.start + offset;
        self.lines.insert(line.start, self.start);
    }

    fn before(&self, place: usize) -> Option<u8> {
        if place > self.start {
            at(self.source, place - 1)
        } else {
            None
        }
    }

    /// Reads what is at a place. Gives where to go on, or none if the rest is unfinished.
    fn step(&mut self, place: usize) -> Option<usize> {
        let next = at(self.source, place + 1);
        match self.source.as_bytes()[place] {
            b'\n' => Some(self.lines.get(&(place + 1)).copied().unwrap_or(place + 1)),
            b'\\' => self.read_escape(place),
            b'$' => self.read_dollar(place),
            b'`' => {
                let end = run_end(self.source, place);
                let close = code_close(self.source, end, end - place);
                if close.is_none() {
                    self.unfinished = Some(Unfinished::Code {
                        start: place,
                        content: end,
                    });
                }
                close.map(|close| close + end - place)
            }
            b'<' => self.read_tag(place),
            b'[' => self.read_link(place, false),
            b'!' if next == Some(b'[') => self.read_link(place, true),
            b'*' | b'_' | b'~' => self.read_emphasis(place),
            _ => Some(place + 1),
        }
    }

    fn leave_out(&mut self, start: usize) -> Option<usize> {
        self.unfinished = Some(Unfinished::Rest { start });
        None
    }

    fn is_on_last_line(&self, from: usize) -> bool {
        !has_line_end(&self.source[from..])
    }

    fn read_escape(&mut self, place: usize) -> Option<usize> {
        let source = self.source;
        let next = at(source, place + 1);
        match next {
            None => return self.leave_out(place),
            Some(b'(') => {
                let end = parenthesis_end(source, place);
                if end.is_some() {
                    return end;
                }
                if self.is_on_last_line(place + 2) {
                    return if place + 2 == source.len() {
                        self.leave_out(place)
                    } else {
                        None
                    };
                }
            }
            Some(b'[') => {
                let end = bracket_math_end(source, place, 3);
                if end.is_some() {
                    return end;
                }
            }
            Some(_) => {}
        }
        Some(place + if is_punctuation(next) { 2 } else { 1 })
    }

    fn read_dollar(&mut self, place: usize) -> Option<usize> {
        let source = self.source;
        if at(source, place + 1) == Some(b'$') {
            return Some(display_end(source, place, 3).unwrap_or_else(|| run_end(source, place)));
        }
        let end = inline_end(source, place);
        if end.is_some() {
            return end;
        }
        if self.is_on_last_line(place + 1) {
            let before = place.checked_sub(1).and_then(|before| at(source, before));
            if place + 1 == source.len()
                && !matches!(before, Some(b'\\' | b'$'))
                && !is_alphanumeric(before)
            {
                return self.leave_out(place);
            }
            if is_unfinished_inline(source, place) {
                return None;
            }
        }
        Some(place + 1)
    }

    fn read_tag(&mut self, place: usize) -> Option<usize> {
        let tail = &self.source[place..];
        if tail.starts_with("<!--") {
            return match find(self.source, "-->", place + 4) {
                Some(close) => Some(close + 3),
                None => self.leave_out(place),
            };
        }
        if let Some(length) = tag_length(tail) {
            return Some(place + length);
        }
        if matches!(tail, "<!" | "<!-") || starts_known_tag(tail) {
            return self.leave_out(place);
        }
        Some(place + 1)
    }

    fn read_link(&mut self, place: usize, is_image: bool) -> Option<usize> {
        let source = self.source;
        let bracket = place + usize::from(is_image);
        let label = bracket + 1;
        if !is_image && is_word(self.before(place)) {
            return Some(place + 1);
        }
        let mut link = OpenLink {
            is_image,
            start: place,
            label,
            label_end: None,
            has_target: false,
        };
        let Some(close) = bracket_close(source, bracket) else {
            self.open.push(Mark::Link(link));
            return if is_image { None } else { Some(label) };
        };
        link.label_end = Some(close);
        let target_end = match at(source, close + 1) {
            None => {
                if is_image || close > label {
                    self.open.push(Mark::Link(link));
                }
                return None;
            }
            Some(b'(') => target_close(source, close + 1),
            Some(b'[') => bracket_close(source, close + 1),
            Some(_) => return Some(label),
        };
        if target_end.is_none() {
            link.has_target = true;
            self.open.push(Mark::Link(link));
        }
        target_end.map(|end| end + 1)
    }

    fn read_emphasis(&mut self, start: usize) -> Option<usize> {
        let source = self.source;
        let mark = source.as_bytes()[start];
        let end = run_end(source, start);
        let count = end - start;
        let before = if start > self.start {
            source[..start].chars().next_back()
        } else {
            None
        };
        let after = source[end..].chars().next();
        let around = Around::new(before, after);
        let emphasis = |count| Mark::Emphasis {
            mark,
            count,
            start: end - count,
            content: end,
        };
        let can_be_opened = |count| {
            if mark == b'~' {
                count == 2
            } else {
                (1..=3).contains(&count)
            }
        };
        let starts_word = around.has_space_before || around.has_punctuation_before;

        if after.is_some() {
            let left = if around.can_close(mark, count) {
                self.close_emphasis(mark, count)
            } else {
                count
            };
            if around.can_open(mark, count) && can_be_opened(left) {
                self.open.push(emphasis(left));
            }
            return Some(end);
        }
        if let Some((_, open_count)) = self
            .last_emphasis(mark)
            .filter(|_| !around.has_space_before)
        {
            if count < open_count && (mark != b'_' || !around.is_after_word) {
                return None;
            }
            if count >= open_count && around.can_close(mark, count) {
                let left = self.close_emphasis(mark, count);
                if can_be_opened(left) && (mark != b'_' || starts_word) {
                    self.open.push(emphasis(left));
                }
                return None;
            }
        }
        if can_be_opened(count) && starts_word {
            self.open.push(emphasis(count));
        }
        None
    }

    /// The last open emphasis with a mark, and how many marks it still has. A link hides what is before it.
    fn last_emphasis(&self, wanted: u8) -> Option<(usize, usize)> {
        for (index, open) in self.open.iter().enumerate().rev() {
            match open {
                Mark::Link(_) => return None,
                Mark::Emphasis { mark, count, .. } if *mark == wanted => {
                    return Some((index, *count));
                }
                Mark::Emphasis { .. } => {}
            }
        }
        None
    }

    /// Closes as much as so many marks can. Gives how many are left.
    fn close_emphasis(&mut self, mark: u8, count: usize) -> usize {
        let mut left = count;
        while left > 0
            && let Some((index, open_count)) = self.last_emphasis(mark)
        {
            if mark == b'~' && left < 2 {
                break;
            }
            let used = if mark == b'~' {
                2
            } else {
                left.min(open_count)
            };
            left -= used;
            if used == open_count {
                self.open.truncate(index);
            } else if let Mark::Emphasis { count, .. } = &mut self.open[index] {
                *count -= used;
            }
        }
        left
    }

    /// The text with everything closed, or none if nothing is open.
    fn close(self) -> Option<String> {
        if self.open.is_empty() && self.unfinished.is_none() {
            return None;
        }
        let mut out = self.source.to_owned();
        // Whether the text ends with a mark that was added here.
        let mut is_closed = false;
        match self.unfinished {
            None => {}
            Some(Unfinished::Rest { start }) => out.truncate(start),
            Some(Unfinished::Code { start, content }) => {
                let length = content - start;
                let code = out[content..].trim_end_matches('`').len() + content;
                if out.len() - code < length {
                    out.truncate(code);
                }
                if is_blank(&out[content..]) {
                    out.truncate(start);
                } else {
                    out.push_str(&"`".repeat(length));
                    is_closed = out.len() > self.source.len();
                }
            }
        }
        for open in self.open.into_iter().rev() {
            is_closed = match open {
                Mark::Link(link) => link.close(&mut out),
                Mark::Emphasis {
                    mark,
                    count,
                    start,
                    content,
                } => {
                    if !is_closed {
                        remove_half(&mut out, mark, count, content);
                    }
                    let is_filled = out.get(content..).is_some_and(|text| !is_blank(text));
                    if is_filled {
                        let end = text_end(&out);
                        out.insert_str(end, &(mark as char).to_string().repeat(count));
                    } else {
                        out.truncate(start);
                    }
                    is_filled
                }
            };
        }
        Some(out)
    }
}

impl OpenLink {
    /// Gives whether a mark was added to the text.
    fn close(self, out: &mut String) -> bool {
        if self.is_image {
            out.truncate(self.start);
            return false;
        }
        let end = self.label_end.unwrap_or(out.len()).min(out.len());
        let has_label = out
            .get(self.label..end)
            .is_some_and(|label| !is_blank(label));
        if has_label {
            out.truncate(end);
            out.push_str("](");
            out.push_str(PENDING_LINK);
            out.push(')');
        } else if self.label_end.is_none() || self.has_target {
            out.truncate(self.start);
        }
        has_label
    }
}

/// Leaves out the first of the marks that would close emphasis.
fn remove_half(out: &mut String, mark: u8, count: usize, content: usize) {
    let text = out.get(content..).unwrap_or_default();
    if is_blank(text) {
        return;
    }
    let marks = text
        .bytes()
        .rev()
        .take_while(|&byte| byte == mark)
        .count()
        .min(count);
    let length = out.len() - marks;
    let before = length.checked_sub(1).and_then(|before| at(out, before));
    let is_half = marks > 0
        && marks < count
        && !matches!(before, None | Some(b' ' | b'\t' | b'\n' | b'\r' | b'\\'));
    if is_half {
        out.truncate(length);
    }
}

/// Where the text ends without spaces, line endings and the marks of quotes, before which emphasis has to close.
fn text_end(out: &str) -> usize {
    let mut end = out.len();
    loop {
        let text = out[..end].trim_end_matches([' ', '\t', '\n', '\r']);
        end = text.len();
        if !text.ends_with('>') {
            return end;
        }
        let line = text.rfind('\n').map_or(0, |end| end + 1);
        if !text[line..]
            .bytes()
            .all(|byte| matches!(byte, b' ' | b'\t' | b'>'))
        {
            return end;
        }
        end = line;
    }
}

fn is_word(byte: Option<u8>) -> bool {
    is_alphanumeric(byte) || byte == Some(b'_')
}

/// What is around a run of marks. It decides whether they can open or close emphasis.
#[derive(Clone, Copy, Debug)]
struct Around {
    has_space_before: bool,
    has_space_after: bool,
    has_punctuation_before: bool,
    has_punctuation_after: bool,
    is_after_word: bool,
    is_before_word: bool,
}

impl Around {
    fn new(before: Option<char>, after: Option<char>) -> Self {
        let is_space = |c: Option<char>| matches!(c, None | Some(' ' | '\t' | '\n' | '\r'));
        let is_word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        Self {
            has_space_before: is_space(before),
            has_space_after: is_space(after),
            has_punctuation_before: before.is_some_and(syntax::is_punctuation),
            has_punctuation_after: after.is_some_and(syntax::is_punctuation),
            is_after_word: is_word(before),
            is_before_word: is_word(after),
        }
    }

    fn is_left(self) -> bool {
        !self.has_space_after
            && (!self.has_punctuation_after || self.has_space_before || self.has_punctuation_before)
    }

    fn is_right(self) -> bool {
        !self.has_space_before
            && (!self.has_punctuation_before || self.has_space_after || self.has_punctuation_after)
    }

    fn can_open(self, mark: u8, count: usize) -> bool {
        match mark {
            // One star between letters is more likely a product.
            b'*' => self.is_left() && !(count == 1 && self.is_after_word && self.is_before_word),
            b'_' => self.is_left() && (!self.is_right() || self.has_punctuation_before),
            _ => count == 2 && !self.has_space_after,
        }
    }

    fn can_close(self, mark: u8, count: usize) -> bool {
        match mark {
            b'*' => self.is_right(),
            b'_' => self.is_right() && (!self.is_left() || self.has_punctuation_after),
            _ => count == 2 && !self.has_space_before,
        }
    }
}

fn bracket_close(source: &str, open: usize) -> Option<usize> {
    let mut depth = 1;
    let mut index = open + 1;
    loop {
        match at(source, index)? {
            b'\\' => index += 1,
            b'`' => {
                let end = run_end(source, index);
                index = code_close(source, end, end - index)? + end - index - 1;
            }
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
}

fn target_close(source: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut quote = None;
    let mut index = open;
    loop {
        let byte = at(source, index)?;
        if byte == b'\\' {
            index += 2;
            continue;
        }
        if let Some(close) = quote {
            if byte == close {
                quote = None;
            }
        } else {
            match byte {
                b'<' => quote = Some(b'>'),
                b'"' | b'\''
                    if index > open
                        && matches!(at(source, index - 1), Some(b' ' | b'\t' | b'\n' | b'\r')) =>
                {
                    quote = Some(byte);
                }
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(index);
                    }
                }
                _ => {}
            }
        }
        index += 1;
    }
}

/// How long the tag or the address in `<>` is that the text starts with.
fn tag_length(text: &str) -> Option<usize> {
    let end = 1 + text[1..].find(['<', '>'])?;
    let inner = text[1..end].strip_prefix('/').unwrap_or(&text[1..end]);
    if !text[end..].starts_with('>') || !inner.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let name = inner
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .unwrap_or(inner.len());
    let rest = &inner[name..];
    let is_tag = matches!(rest, "" | "/") || rest.starts_with(is_space);
    let is_address =
        scheme_end(&text[1..end]).is_some_and(|scheme| !text[1 + scheme..end].contains(is_space));
    (is_tag || is_address).then_some(end + 1)
}

#[rustfmt::skip]
const KNOWN_TAGS: [&str; 30] = [
    "a", "article", "b", "blockquote", "br", "code", "details", "div", "em", "h1", "h2", "h3", "h4", "h5", "h6", "i",
    "img", "li", "ol", "p", "pre", "section", "span", "strong", "summary", "table", "td", "th", "tr", "ul",
];

/// Whether the text could become a tag that Paseo knows.
fn starts_known_tag(text: &str) -> bool {
    if text.contains(['\n', '>']) {
        return false;
    }
    let rest = &text[1..];
    let inner = rest.strip_prefix('/').unwrap_or(rest);
    let is_closing = inner.len() < rest.len();
    if inner.is_empty() {
        return is_closing;
    }
    let end = inner
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .unwrap_or(inner.len());
    let name = inner[..end].to_ascii_lowercase();
    let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && (end == inner.len() || inner[end..].starts_with(|c| c == '/' || is_space(c)));
    is_name
        && (KNOWN_TAGS.contains(&name.as_str())
            || end == inner.len()
                && (is_closing || name.len() >= 2)
                && KNOWN_TAGS.iter().any(|tag| tag.starts_with(&name)))
}
