//! Lines of HTML.

use super::{
    code::Code,
    constructs::Construct,
    token::{Event, Kind},
    tokenizer::{Shared, Tokenizer},
};

const BLOCK_NAMES: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];
const RAW_NAMES: &[&str] = &["pre", "script", "style", "textarea"];
const RAW_NAME_MAX: usize = 8;
const CDATA: &[u8] = b"CDATA[";

/// What starts the HTML, which decides what ends it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Start {
    Raw,
    Comment,
    Instruction,
    Declaration,
    Cdata,
    /// Ends before a blank line.
    Basic,
    Complete,
}

impl Start {
    fn ends_before_blank_line(self) -> bool {
        matches!(self, Self::Basic | Self::Complete)
    }
}

/// How much of what ends the HTML was there.
#[derive(Clone, Copy)]
enum End {
    None,
    /// `-` or `]`.
    First,
    /// Only `>` is missing.
    Declaration,
    RawOpen,
    Rest,
}

pub async fn block(t: &Tokenizer, interrupt: bool) -> bool {
    t.enter(Kind::HtmlFlow);
    t.enter(Kind::HtmlFlowData);
    t.consume();
    let Some((start, end)) = start(t, interrupt).await else {
        return false;
    };
    // A paragraph only has to know that this ends it. Paseo's reader still goes on after a complete tag.
    if !interrupt || start == Start::Complete {
        rest(t, start, end).await;
    }
    true
}

async fn start(t: &Tokenizer, interrupt: bool) -> Option<(Start, End)> {
    match t.peek().await.ascii() {
        b'!' => {
            t.consume();
            let code = t.peek().await;
            match code.ascii() {
                b'-' => {
                    t.consume();
                    if t.peek().await.ascii() != b'-' {
                        return None;
                    }
                    t.consume();
                    Some((Start::Comment, End::Declaration))
                }
                b'[' => {
                    t.consume();
                    for &expected in CDATA {
                        if t.peek().await.ascii() != expected {
                            return None;
                        }
                        t.consume();
                    }
                    Some((Start::Cdata, End::None))
                }
                _ if code.is_alpha() => {
                    t.consume();
                    Some((Start::Declaration, End::Declaration))
                }
                _ => None,
            }
        }
        b'?' => {
            t.consume();
            Some((Start::Instruction, End::Declaration))
        }
        b'/' => {
            t.consume();
            tag(t, true, interrupt).await
        }
        _ => tag(t, false, interrupt).await,
    }
}

async fn tag(t: &Tokenizer, closing: bool, interrupt: bool) -> Option<(Start, End)> {
    let start = t.now();
    if !t.peek().await.is_alpha() {
        return None;
    }
    let code = t
        .consume_while(|code| code.ascii() == b'-' || code.is_alphanumeric())
        .await;
    let slash = code.ascii() == b'/';
    if !(code.is_end() || slash || code.ascii() == b'>' || code.is_line_ending_or_space()) {
        return None;
    }
    let name = t.text_since(start).to_ascii_lowercase();
    if !slash && !closing && RAW_NAMES.contains(&name.as_str()) {
        return Some((Start::Raw, End::None));
    }
    if BLOCK_NAMES.contains(&name.as_str()) {
        if slash {
            t.consume();
            if t.peek().await.ascii() != b'>' {
                return None;
            }
            t.consume();
        }
        return Some((Start::Basic, End::None));
    }
    // Any other tag has to be complete, and alone on its line.
    if interrupt && !t.is_lazy_line() {
        return None;
    }
    if closing {
        t.consume_while(Code::is_space).await;
    } else {
        attributes(t).await?;
    }
    if t.peek().await.ascii() != b'>' {
        return None;
    }
    t.consume();
    t.consume_while(Code::is_space)
        .await
        .ends_line()
        .then_some((Start::Complete, End::None))
}

async fn attributes(t: &Tokenizer) -> Option<()> {
    loop {
        let code = t.consume_while(Code::is_space).await;
        if code.ascii() == b'/' {
            t.consume();
            return Some(());
        }
        if !(matches!(code.ascii(), b':' | b'_') || code.is_alpha()) {
            return Some(());
        }
        let is_name = |code: Code| {
            matches!(code.ascii(), b'-' | b'.' | b':' | b'_') || code.is_alphanumeric()
        };
        t.consume_while(is_name).await;
        while t.consume_while(Code::is_space).await.ascii() == b'=' {
            t.consume();
            let code = t.consume_while(Code::is_space).await;
            match code.ascii() {
                b'<' | b'=' | b'>' | b'`' => return None,
                _ if code.is_end() => return None,
                b'"' | b'\'' => {
                    t.consume();
                    if t.consume_while(|other| other != code && !other.is_line_ending())
                        .await
                        != code
                    {
                        return None;
                    }
                    t.consume();
                    let code = t.peek().await;
                    if !(matches!(code.ascii(), b'/' | b'>') || code.is_space()) {
                        return None;
                    }
                    break;
                }
                _ => {
                    let is_value = |code: Code| {
                        !matches!(
                            code.ascii(),
                            b'"' | b'\'' | b'/' | b'<' | b'=' | b'>' | b'`'
                        ) && !code.is_line_ending_or_space()
                    };
                    t.consume_while(is_value).await;
                }
            }
        }
    }
}

/// Goes on to the end of the HTML.
async fn rest(t: &Tokenizer, start: Start, mut end: End) {
    loop {
        let code = t.peek().await;
        let c = code.ascii();
        match end {
            End::Rest if !code.ends_line() => {
                t.consume();
                continue;
            }
            End::Rest => {
                t.exit();
                break;
            }
            End::Declaration if c == b'>' => {
                t.consume();
                end = End::Rest;
                continue;
            }
            End::Declaration if c == b'-' && start == Start::Comment => {
                t.consume();
                continue;
            }
            End::First
                if c == b'-' && start == Start::Comment || c == b']' && start == Start::Cdata =>
            {
                t.consume();
                end = End::Declaration;
                continue;
            }
            End::RawOpen if c == b'/' => {
                t.consume();
                if raw_name(t).await {
                    t.consume();
                    end = End::Rest;
                    continue;
                }
            }
            _ => {}
        }
        let code = t.peek().await;
        end = match (start, code.ascii()) {
            (Start::Comment, b'-') | (Start::Cdata, b']') => End::First,
            (Start::Raw, b'<') => End::RawOpen,
            (Start::Declaration, b'>') => End::Rest,
            (Start::Instruction, b'?') => End::Declaration,
            _ => End::None,
        };
        if !code.ends_line() {
            t.consume();
            continue;
        }
        t.exit();
        if code.is_line_ending()
            && start.ends_before_blank_line()
            && t.check(Construct::BlankLineAfter).await
        {
            break;
        }
        // Lines without anything are no data.
        while t.check(Construct::SameContainerLine).await {
            t.mark(Kind::LineEnding);
            if !t.peek().await.ends_line() {
                break;
            }
        }
        if t.peek().await.ends_line() {
            break;
        }
        t.enter(Kind::HtmlFlowData);
    }
    t.exit();
}

/// Whether the name of a raw element is there, with `>` after it.
async fn raw_name(t: &Tokenizer) -> bool {
    let start = t.now();
    while t.peek().await.is_alpha() && t.now().index - start.index < RAW_NAME_MAX {
        t.consume();
    }
    t.peek().await.ascii() == b'>'
        && RAW_NAMES.contains(&t.text_since(start).to_ascii_lowercase().as_str())
}

pub async fn blank_line_after(t: &Tokenizer) -> bool {
    t.mark(Kind::LineEnding);
    t.attempt(Construct::BlankLine).await
}

/// Counts the spaces before the first line to the HTML.
pub fn resolve(events: &mut Vec<Event>, shared: &Shared) {
    let is_start = |event: &Event| event.enter && shared.kind(*event) == Kind::HtmlFlow;
    let index = events
        .iter()
        .rposition(is_start)
        .expect("the HTML was just read");
    if index > 1 && shared.kind(events[index - 2]) == Kind::LinePrefix {
        let start = shared.start(events[index - 2].token);
        for event in &events[index..=index + 1] {
            shared.set(event.token, |token| token.start = start);
        }
        events.drain(index - 2..index);
    }
}
