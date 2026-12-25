//! Where blocks of HTML start and end. The only one that is shown is a video.

use super::text::*;

/// How a block of HTML started, which says how it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HtmlBlock {
    /// Ends with the closing tag of a script, a style or the like.
    Verbatim,
    Comment,
    Instruction,
    /// Also `<![CDATA[`, which md4c never gets to.
    Declaration,
    /// Ends with an empty line.
    Known,
    /// The same, but it cannot end a paragraph.
    Other,
}

const VERBATIM: [&[u8]; 4] = [b"pre", b"script", b"style", b"textarea"];

/// The first name that fits counts, so `basefont` is not found because of `base`, as in md4c.
#[rustfmt::skip]
const KNOWN: [&str; 63] = [
    "address", "article", "aside", "base", "basefont", "blockquote", "body", "caption", "center", "col", "colgroup",
    "dd", "details", "dialog", "dir", "div", "dl", "dt", "fieldset", "figcaption", "figure", "footer", "form",
    "frame", "frameset", "h1", "h2", "h3", "h4", "h5", "h6", "head", "header", "hr", "html", "iframe", "legend", "li",
    "link", "main", "menu", "menuitem", "nav", "noframes", "ol", "optgroup", "option", "p", "param", "search",
    "section", "summary", "table", "tbody", "td", "tfoot", "th", "thead", "title", "tr", "track", "ul", "video",
];

fn starts_with(text: &[u8], name: &[u8]) -> bool {
    text.get(..name.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(name))
}

impl HtmlBlock {
    /// Which block starts at `beg`, where a `<` is.
    pub fn starting_at(text: &[u8], beg: usize) -> Option<Self> {
        let rest = &text[beg + 1..];
        if VERBATIM.iter().any(|name| starts_with(rest, name)) {
            return Some(Self::Verbatim);
        }
        if rest.starts_with(b"!--") && rest.len() > 3 {
            return Some(Self::Comment);
        }
        if rest.first() == Some(&b'?') {
            return Some(Self::Instruction);
        }
        if rest.first() == Some(&b'!') && rest.get(1).is_some_and(u8::is_ascii) {
            return Some(Self::Declaration);
        }
        let mut name = rest;
        if rest.len() > 1
            && (rest[0].is_ascii_alphabetic() || rest[0] == b'/' && rest[1].is_ascii_alphabetic())
        {
            name = rest.strip_prefix(b"/").unwrap_or(rest);
            if let Some(known) = KNOWN
                .iter()
                .find(|known| starts_with(name, known.as_bytes()))
            {
                match &name[known.len()..] {
                    [] | [b' ' | b'\t' | b'\r' | b'\n' | b'>', ..] | [b'/', b'>', ..] => {
                        return Some(Self::Known);
                    }
                    _ => {}
                }
            }
        }
        if name.len() > 1
            && let Some(mut end) = tag_end(text, beg)
        {
            while end < text.len() && is_whitespace(text[end]) {
                end += 1;
            }
            if end >= text.len() || is_newline(text[end]) {
                return Some(Self::Other);
            }
        }
        None
    }

    /// Whether the block ends in the line that goes on at `beg`, and how far the line was read.
    pub fn ends_in(self, text: &[u8], beg: usize) -> (bool, usize) {
        match self {
            Self::Verbatim => {
                let mut off = beg;
                while off + 1 < text.len() && !is_newline(text[off]) {
                    if text[off..].starts_with(b"</") {
                        let rest = &text[off + 2..];
                        let closes = |name: &&&[u8]| {
                            starts_with(rest, name) && rest.get(name.len()) == Some(&b'>')
                        };
                        if let Some(name) = VERBATIM.iter().find(closes) {
                            return (true, off + 2 + name.len() + 1);
                        }
                    }
                    off += 1;
                }
                (false, off)
            }
            Self::Comment => find_in_line(text, beg, b"-->"),
            Self::Instruction => find_in_line(text, beg, b"?>"),
            Self::Declaration => find_in_line(text, beg, b">"),
            Self::Known | Self::Other => (beg >= text.len() || is_newline(text[beg]), beg),
        }
    }

    pub fn ends_with_empty_line(self) -> bool {
        matches!(self, Self::Known | Self::Other)
    }
}

/// Like md4c, this does not find something at the very end of the source.
fn find_in_line(text: &[u8], beg: usize, what: &[u8]) -> (bool, usize) {
    let mut off = beg;
    while off + what.len() < text.len() && !is_newline(text[off]) {
        if text[off..].starts_with(what) {
            return (true, off + what.len());
        }
        off += 1;
    }
    (false, off)
}

/// The end of the whole tag that starts at `beg`, if it is on one line.
fn tag_end(text: &[u8], beg: usize) -> Option<usize> {
    #[derive(Clone, Copy, PartialEq)]
    enum At {
        ClosingTag,
        /// After a name or a value, where space has to come before the next attribute.
        Value,
        Space,
        Attribute,
        Equals,
        Unquoted,
        Quoted(u8),
    }
    let mut off = beg + 1;
    let mut state = At::Value;
    if text.get(off) == Some(&b'/') {
        state = At::ClosingTag;
        off += 1;
    }
    if !text.get(off)?.is_ascii_alphabetic() {
        return None;
    }
    off += 1;
    while text
        .get(off)
        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'-')
    {
        off += 1;
    }
    loop {
        let c = *text.get(off).filter(|c| !is_newline(**c))?;
        let may_end = matches!(
            state,
            At::ClosingTag | At::Value | At::Space | At::Attribute
        );
        match state {
            At::Unquoted if is_blank(c) || b"\"'=<>`".contains(&c) => {
                state = At::Value;
                continue;
            }
            At::Quoted(quote) if c == quote => state = At::Value,
            At::Unquoted | At::Quoted(_) => {}
            _ if is_whitespace(c) => {
                if state == At::Value {
                    state = At::Space;
                }
            }
            _ if may_end && c == b'>' => return Some(off + 1),
            _ if may_end && text[off..].starts_with(b"/>") => return Some(off + 2),
            At::Space | At::Attribute if c.is_ascii_alphabetic() || matches!(c, b'_' | b':') => {
                let is_part = |c: &&u8| c.is_ascii_alphanumeric() || b"_.:-".contains(c);
                off += 1 + text[off + 1..].iter().take_while(is_part).count();
                state = At::Attribute;
                continue;
            }
            At::Attribute if c == b'=' => state = At::Equals,
            At::Equals => {
                state = match c {
                    b'"' | b'\'' => At::Quoted(c),
                    b'=' | b'<' | b'>' | b'`' => return None,
                    _ => At::Unquoted,
                }
            }
            _ => return None,
        }
        off += 1;
    }
}

/// The address of a video, if this block of HTML starts with one.
pub fn video_url(html: &[u8]) -> Option<String> {
    let is_space = |c: &u8| matches!(c, b' ' | b'\t'..=b'\r');
    let skip = |at: usize| at + html[at..].iter().take_while(|c| is_space(c)).count();
    let until = |at: usize, ends: &[u8]| {
        let is_part = |c: &&u8| !is_space(c) && !ends.contains(c);
        at + html[at..].iter().take_while(is_part).count()
    };
    let start = skip(0);
    if html.get(start) != Some(&b'<') || html.get(start + 1) == Some(&b'/') {
        return None;
    }
    let start = skip(start + 1);
    let mut at = until(start, b">/");
    if !html[start..at].eq_ignore_ascii_case(b"video") {
        return None;
    }
    let mut url = None;
    loop {
        at = skip(at);
        if matches!(html.get(at), None | Some(b'>' | b'/')) {
            break;
        }
        let name = at..until(at, b"=>/");
        if name.is_empty() {
            at += 1;
            continue;
        }
        at = skip(name.end);
        let mut value = 0..0;
        if html.get(at) == Some(&b'=') {
            at = skip(at + 1);
            if let Some(quote) = html.get(at).filter(|c| matches!(c, b'"' | b'\'')) {
                let end = html[at + 1..].iter().position(|c| c == quote);
                value = at + 1..end.map_or(html.len(), |end| at + 1 + end);
                at = html.len().min(value.end + 1);
            } else {
                value = at..until(at, b">/");
                at = value.end;
            }
        }
        if html[name].eq_ignore_ascii_case(b"src") {
            url = Some(string(&html[value]));
        }
    }
    url.filter(|url| !url.is_empty())
}
