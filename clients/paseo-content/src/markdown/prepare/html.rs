//! Turns the HTML that people write in comments into markdown, because the reader shows no HTML.

use std::{borrow::Cow, ops::Range};

use super::math::{is_in, scan};
use crate::characters::{find, is_blank, is_space, trim};
use crate::markdown::syntax::{
    Extensions, Kind, Tree, decode_attribute, decode_reference, outline,
};

/// A line break that doesn't end the row of a table. The spaces keep it apart from marks and addresses.
pub const CELL_BREAK: &str = " \u{2028} ";

const NO_HTML: Extensions = Extensions {
    html: false,
    tables: false,
};

fn is_block_tag(name: &str) -> bool {
    matches!(
        name,
        "div"
            | "p"
            | "table"
            | "tr"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "section"
            | "article"
            | "ul"
            | "ol"
            | "li"
            | "blockquote"
            | "pre"
    )
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn starts_with_tag(text: &str, tag: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= tag.len()
        && bytes[..tag.len()].eq_ignore_ascii_case(tag.as_bytes())
        && !bytes.get(tag.len()).is_some_and(|&byte| is_word(byte))
}

/// What is between a tag and the one that closes it, and where that one ends.
fn pair(text: &str, name: &str) -> Option<(Range<usize>, usize)> {
    if !text.starts_with('<') || !starts_with_tag(&text[1..], name) {
        return None;
    }
    let start = find(text, ">", 1)? + 1;
    let mut from = start;
    loop {
        let close = find(text, "</", from)?;
        from = close + 2;
        let Some(end) = from
            .checked_add(name.len())
            .filter(|&end| text.is_char_boundary(end))
        else {
            continue;
        };
        if text.len() >= end && text[from..end].eq_ignore_ascii_case(name) {
            let rest = text[end..].trim_start_matches(is_space);
            if rest.starts_with('>') {
                return Some((start..close, text.len() - rest.len() + 1));
            }
        }
    }
}

fn skip(text: &str, from: usize, fits: impl Fn(u8) -> bool) -> usize {
    from + text.as_bytes()[from..]
        .iter()
        .take_while(|&&byte| fits(byte))
        .count()
}

fn skip_spaces(text: &str, from: usize) -> usize {
    text.len() - text[from..].trim_start_matches(is_space).len()
}

/// Where the tag ends that the text starts with.
fn tag_end(text: &str) -> Option<usize> {
    let is_closing = text.starts_with("</");
    let start = if is_closing { 2 } else { 1 };
    if !text.as_bytes().get(start)?.is_ascii_alphabetic() {
        return None;
    }
    let mut end = skip(text, start, |byte| {
        byte.is_ascii_alphanumeric() || byte == b'-'
    });
    if !is_closing {
        while let Some(after) = attribute_end(text, end) {
            end = after;
        }
    }
    end = skip_spaces(text, end);
    if !is_closing && text[end..].starts_with('/') {
        end += 1;
    }
    text[end..].starts_with('>').then_some(end + 1)
}

fn attribute_end(text: &str, from: usize) -> Option<usize> {
    let start = skip_spaces(text, from);
    let first = *text.as_bytes().get(start)?;
    if start == from || !(first.is_ascii_alphabetic() || matches!(first, b'_' | b':')) {
        return None;
    }
    let end = skip(text, start, |byte| {
        is_word(byte) || matches!(byte, b'.' | b':' | b'-')
    });
    let equals = skip_spaces(text, end);
    if !text[equals..].starts_with('=') {
        return Some(end);
    }
    let value = skip_spaces(text, equals + 1);
    let value_end = match text[value..].chars().next() {
        Some(quote @ ('"' | '\'')) => text[value + 1..]
            .find(quote)
            .map(|length| value + 1 + length + 1),
        _ => {
            let length = text[value..].find(|c| is_space(c) || "\"'=<>`".contains(c));
            Some(length.map_or(text.len(), |length| value + length)).filter(|&end| end > value)
        }
    };
    Some(value_end.unwrap_or(end))
}

/// Where the comment, the tag, or the code or title with both its tags ends that the text starts with.
fn html_end(text: &str) -> Option<usize> {
    if text.starts_with("<!--")
        && let Some(close) = find(text, "-->", 4)
    {
        return Some(close + 3);
    }
    pair(text, "code")
        .or_else(|| pair(text, "summary"))
        .map(|(_, end)| end)
        .or_else(|| tag_end(text))
}

/// All HTML in a text, except after a backslash.
fn all_html(text: &str) -> impl Iterator<Item = Range<usize>> {
    let mut from = 0;
    std::iter::from_fn(move || {
        loop {
            let start = find(text, "<", from)?;
            from = start + 1;
            if start > 0 && text.as_bytes()[start - 1] == b'\\' {
                continue;
            }
            if let Some(length) = html_end(&text[start..]) {
                from = start + length;
                return Some(start..from);
            }
        }
    })
}

/// The name after `<` or `</`, in small letters.
fn tag_name(raw: &str) -> String {
    let start = if raw.starts_with("</") { 2 } else { 1 };
    raw[start..skip(raw, start, |byte| is_word(byte) || byte == b'-')].to_ascii_lowercase()
}

/// The value of an attribute of a tag. A browser reads tags a bit differently than the rest here.
fn attribute(tag: &str, wanted: &str) -> Option<String> {
    let is_space = |byte: u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c');
    let is_end = |byte: u8| is_space(byte) || matches!(byte, b'/' | b'>');
    let bytes = tag.as_bytes();
    let mut index = skip(tag, 1, |byte| !is_end(byte));
    let mut found = None;
    loop {
        index = skip(tag, index, |byte| is_space(byte) || byte == b'/');
        if *bytes.get(index)? == b'>' {
            return found;
        }
        let name = index;
        index = skip(tag, index + 1, |byte| !is_end(byte) && byte != b'=');
        let name = &tag[name..index];
        index = skip(tag, index, is_space);
        let mut value = "";
        if bytes.get(index) == Some(&b'=') {
            index = skip(tag, index + 1, is_space);
            let quote = bytes
                .get(index)
                .copied()
                .filter(|byte| matches!(byte, b'"' | b'\''));
            let start = index + usize::from(quote.is_some());
            index = match quote {
                Some(quote) => skip(tag, start, |byte| byte != quote),
                None => skip(tag, start, |byte| !is_space(byte) && byte != b'>'),
            };
            value = &tag[start..index];
            index += usize::from(quote.is_some());
        }
        if found.is_none() && name.eq_ignore_ascii_case(wanted) {
            found = Some(decode_attribute(value));
        }
    }
}

/// An address that can stand between `<` and `>`.
fn address(url: &str) -> String {
    let mut address = String::with_capacity(url.len());
    for c in url.chars() {
        match c {
            '<' => address.push_str("%3C"),
            '>' => address.push_str("%3E"),
            '\r' => address.push_str("%0D"),
            '\n' => address.push_str("%0A"),
            _ => address.push(c),
        }
    }
    address
}

fn inline_code(content: &str) -> String {
    let mut decoded = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let (size, value) = decode_reference(rest).unwrap_or((1, "&".into()));
        decoded.push_str(&value);
        rest = &rest[size..];
    }
    decoded.push_str(rest);
    let longest = decoded.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let marks = "`".repeat(longest + 1);
    let space = if decoded.starts_with('`') || decoded.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{marks}{space}{decoded}{space}{marks}")
}

/// Puts backslashes before the brackets in the text of an image.
pub fn escape_label(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '[' | ']' | '\\') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

/// A title is one bold paragraph, also if its HTML has headings or blocks.
fn summary(content: &str) -> String {
    let title = normalize(content);
    let title = trim(&title);
    let tree = outline(
        title,
        Extensions {
            html: true,
            tables: false,
        },
    );
    let blocks: Vec<_> = tree
        .blocks()
        .map(|block| &title[block.range.clone()])
        .collect();
    format!("**{}**\n\n", blocks.join(" "))
}

struct Tag {
    name: String,
    end: usize,
}

struct Converter<'s> {
    source: &'s str,
    /// Code and math, in which `<` is no HTML.
    protected: Vec<Range<usize>>,
    tables: Vec<Range<usize>>,
    /// The addresses of the links that are open.
    links: Vec<Option<String>>,
    last_tag: Option<Tag>,
}

impl<'s> Converter<'s> {
    fn convert(&mut self, range: Range<usize>) -> Cow<'s, str> {
        let source = self.source;
        let raw = &source[range.clone()];
        if is_in(&self.protected, range.start) {
            return raw.into();
        }
        if raw.starts_with("<!--") {
            return "".into();
        }
        if let Some((content, _)) = pair(raw, "summary") {
            return summary(&raw[content]).into();
        }
        if let Some((content, _)) = pair(raw, "code") {
            return inline_code(&raw[content]).into();
        }
        let is_closing = raw.starts_with("</");
        let name = tag_name(raw);
        let is_after_block = match &self.last_tag {
            Some(tag) => is_block_tag(&tag.name) && is_blank(&source[tag.end..range.start]),
            None => is_blank(&source[..range.start]),
        };
        let after = &source[range.end..];
        let text: Cow<str> = match name.as_str() {
            "b" | "strong" => "**".into(),
            "i" | "em" => "*".into(),
            // The original looks this one up in an object that has it from JavaScript.
            "constructor" => "function Object() { [native code] }".into(),
            "br" if is_closing => "".into(),
            "br" if self.tables.iter().any(|table| table.contains(&range.start)) => {
                CELL_BREAK.into()
            }
            "br" => "  \n".into(),
            "summary" => if is_closing { "**\n\n" } else { "**" }.into(),
            "details" if is_closing => if after.is_empty() { "" } else { "\n\n" }.into(),
            "details" => if range.start == 0 { "" } else { "\n\n" }.into(),
            "td" | "th"
                if is_closing
                    && (starts_with_tag(after, "<td") || starts_with_tag(after, "<th")) =>
            {
                " ".into()
            }
            "a" if is_closing => match self.links.pop() {
                Some(Some(url)) => format!("](<{}>)", address(&url)).into(),
                _ => "".into(),
            },
            "a" => {
                let url = attribute(raw, "href");
                let text = if url.is_some() { "[" } else { "" };
                self.links.push(url);
                text.into()
            }
            "img" if !is_closing => {
                let alt = attribute(raw, "alt").unwrap_or_default();
                match attribute(raw, "src").filter(|url| !url.is_empty()) {
                    Some(url) => format!("![{}](<{}>)", escape_label(&alt), address(&url)).into(),
                    None => alt.into(),
                }
            }
            name if is_block_tag(name) => {
                let is_edge = if is_closing {
                    ends_block(after)
                } else {
                    is_after_block
                };
                if is_edge { "" } else { "\n\n" }.into()
            }
            _ => "".into(),
        };
        self.last_tag = Some(Tag {
            name,
            end: range.end,
        });
        text
    }
}

/// Whether a block ends here anyway.
fn ends_block(after: &str) -> bool {
    let next = after.trim_start_matches(is_space);
    next.is_empty()
        || after.starts_with("\n\n")
        || next.starts_with("</") && is_block_tag(&tag_name(next))
}

/// Writes the HTML in a text as markdown. Code stays as it is.
pub fn normalize(source: &str) -> String {
    if !source.contains('<') {
        return source.to_owned();
    }
    // In HTML this reader sees no code, so it has to take the HTML for text.
    let code = ranges(&outline(source, NO_HTML), |kind| {
        matches!(kind, Kind::Code(_) | Kind::InlineCode(_))
    });
    let protected = merge(code, scan(source));
    let has_breaks = source
        .as_bytes()
        .windows(3)
        .any(|part| part.eq_ignore_ascii_case(b"<br"));
    let tables = if has_breaks {
        tables(source, &protected)
    } else {
        Vec::new()
    };
    let mut converter = Converter {
        source,
        protected,
        tables,
        links: Vec::new(),
        last_tag: None,
    };
    let tree = outline(
        source,
        Extensions {
            html: true,
            tables: false,
        },
    );
    let mut out = String::with_capacity(source.len());
    let mut done = 0;
    for html in ranges(&tree, |kind| matches!(kind, Kind::Html(_))) {
        if html.start < done {
            continue;
        }
        out.push_str(&source[done..html.start]);
        // The tags of code in a line are apart in the tree, but the code between them has to stay as it is.
        let rest = &source[html.start..];
        let paired = pair(rest, "code")
            .or_else(|| pair(rest, "summary"))
            .map_or(0, |(_, end)| end);
        let end = html.end.max(html.start + paired);
        done = html.start;
        for part in all_html(&source[html.start..end]) {
            let part = html.start + part.start..html.start + part.end;
            out.push_str(&source[done..part.start]);
            done = part.end;
            out.push_str(&converter.convert(part));
        }
        out.push_str(&source[done..end]);
        done = end;
    }
    out + &source[done..]
}

/// Where the nodes of a kind are. What is in them is left out.
fn ranges(tree: &Tree, is_wanted: impl Fn(&Kind) -> bool) -> Vec<Range<usize>> {
    tree.walk(Tree::ROOT)
        .map(|node| tree.get(node))
        .filter(|node| is_wanted(&node.kind))
        .map(|node| node.range.clone())
        .collect()
}

fn merge(mut ranges: Vec<Range<usize>>, more: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.extend(more);
    ranges.sort_by_key(|range| range.start);
    ranges.dedup_by(|next, last| {
        let touches = next.start <= last.end;
        if touches {
            last.end = last.end.max(next.end);
        }
        touches
    });
    ranges
}

/// A text without the tags around its tables, and how its places differ from those of the source.
#[derive(Default)]
struct Blanked {
    text: String,
    /// From a place on, how much further it is in the source.
    shifts: Vec<(usize, usize)>,
}

impl Blanked {
    /// Leaves out a piece. The reader counts a space for each UTF-16 unit.
    fn push_blank(&mut self, raw: &str, ends_line: bool) {
        for c in raw.chars() {
            self.text.push_str(if c == '\n' {
                "\n"
            } else {
                &"  "[..c.len_utf16()]
            });
        }
        if ends_line {
            self.text.pop();
            self.text.push('\n');
        }
        let lost: usize = raw.chars().map(|c| c.len_utf8() - c.len_utf16()).sum();
        if lost > 0 {
            let before = self.shifts.last().map_or(0, |&(_, shift)| shift);
            self.shifts.push((self.text.len(), before + lost));
        }
    }

    fn in_source(&self, place: usize) -> usize {
        let after = self.shifts.partition_point(|&(start, _)| start <= place);
        place + after.checked_sub(1).map_or(0, |last| self.shifts[last].1)
    }
}

/// Where tables are, also those with tags around them.
fn tables(source: &str, protected: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut blanked = Blanked::default();
    let mut done = 0;
    let mut has_text = false;
    for html in all_html(source) {
        let before = &source[done..html.start];
        let line = before.rsplit('\n').next().unwrap_or(before);
        has_text = has_text && line.len() == before.len()
            || line.contains(|c| !matches!(c, ' ' | '\t' | '\r'));
        blanked.text.push_str(before);
        done = html.end;

        let raw = &source[html.clone()];
        let is_code = is_in(protected, html.start);
        if !is_code && is_wrapper(raw) {
            let ends_line = !has_text && !raw.ends_with('\n');
            blanked.push_blank(raw, ends_line);
            has_text &= ends_line || !raw.contains('\n');
            continue;
        }
        blanked.text.push_str(raw);
        let last_line = raw.rsplit('\n').next().unwrap_or(raw);
        if (is_code || starts_with_tag(raw, "<code")) && !is_blank(last_line) {
            has_text = true;
        } else if raw.contains('\n') {
            has_text = false;
        }
    }
    blanked.text.push_str(&source[done..]);
    let tree = outline(
        &blanked.text,
        Extensions {
            html: false,
            tables: true,
        },
    );
    ranges(&tree, |kind| matches!(kind, Kind::Table))
        .into_iter()
        .map(|table| blanked.in_source(table.start)..blanked.in_source(table.end))
        .collect()
}

/// Whether a tag can stand around a table.
fn is_wrapper(raw: &str) -> bool {
    let name = tag_name(raw);
    raw.starts_with("<!--") || name == "summary" || name == "details" || is_block_tag(&name)
}
