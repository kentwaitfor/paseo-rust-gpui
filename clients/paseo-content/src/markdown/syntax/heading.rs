//! Headings, and lines across.

use super::{
    token::{Event, Inside, Kind, Token},
    tokenizer::{Shared, Tokenizer},
};

const LEVEL_MAX: usize = 6;
const BREAK_MIN: usize = 3;

pub async fn atx(t: &Tokenizer) -> bool {
    t.enter(Kind::AtxHeading);
    t.enter(Kind::AtxHeadingSequence);
    let start = t.now().index;
    while t.peek().await.ascii() == b'#' && t.now().index - start < LEVEL_MAX {
        t.consume();
    }
    let code = t.peek().await;
    if !code.is_end() && !code.is_line_ending_or_space() {
        return false;
    }
    t.exit();
    loop {
        let code = t.peek().await;
        if code.ends_line() {
            t.exit();
            return true;
        }
        if code.is_space() {
            t.space(Kind::Whitespace, None).await;
        } else if code.ascii() == b'#' {
            t.enter(Kind::AtxHeadingSequence);
            t.consume_while(|code| code.ascii() == b'#').await;
            t.exit();
        } else {
            t.enter(Kind::AtxHeadingText);
            t.consume_while(|code| code.ascii() != b'#' && !code.is_line_ending_or_space())
                .await;
            t.exit();
        }
    }
}

/// Makes one text of what is between the marks at the start and the end.
pub fn resolve_atx(events: &mut Vec<Event>, from: usize, shared: &Shared) {
    let own = &events[from..];
    let kind = |index: usize| shared.kind(own[index]);
    let mut end = own.len() - 2;
    let mut start = 3;
    if kind(start) == Kind::Whitespace {
        start += 2;
    }
    if end > start + 2 && kind(end) == Kind::Whitespace {
        end -= 2;
    }
    if kind(end) == Kind::AtxHeadingSequence
        && (start + 1 == end || (end > start + 4 && kind(end - 2) == Kind::Whitespace))
    {
        end -= if start + 1 == end { 2 } else { 4 };
    }
    if end > start {
        let stream = own[start].stream;
        let (first, last) = (shared.start(own[start].token), shared.end(own[end].token));
        let content = shared.add(Token::new(Kind::AtxHeadingText, first, last));
        let text = shared.add(Token::new(Kind::Chunk(Inside::Text), first, last));
        let event = |enter, token| Event {
            enter,
            token,
            stream,
        };
        events.splice(
            from + start..=from + end,
            [
                event(true, content),
                event(true, text),
                event(false, text),
                event(false, content),
            ],
        );
    }
}

pub async fn setext_underline(t: &Tokenizer, interrupt: bool) -> bool {
    let marker = t.peek().await;
    let after_paragraph = t
        .events
        .borrow()
        .iter()
        .rev()
        .map(|&event| t.shared.kind(event))
        .find(|kind| !matches!(kind, Kind::LineEnding | Kind::LinePrefix | Kind::Content))
        == Some(Kind::Paragraph);
    if t.is_lazy_line() || !(interrupt || after_paragraph) {
        return false;
    }
    t.enter(Kind::SetextHeadingLine);
    t.enter(Kind::SetextHeadingLineSequence);
    t.consume_while(|code| code == marker).await;
    t.exit();
    t.space(Kind::LineSuffix, None).await;
    if !t.peek().await.ends_line() {
        return false;
    }
    t.exit();
    true
}

/// Makes a heading of the paragraph above the line.
pub fn resolve_setext(events: &mut Vec<Event>, shared: &Shared) {
    let mut index = events.len();
    let mut text = None;
    let mut definition = None;
    let content = loop {
        index -= 1;
        let event = events[index];
        match (event.enter, shared.kind(event)) {
            (true, Kind::Content) => break index,
            (true, Kind::Paragraph) => text = Some(index),
            (true, _) => {}
            (false, Kind::Content) => {
                events.remove(index);
                if definition.is_none()
                    && events
                        .get(index)
                        .is_some_and(|&event| shared.kind(event) == Kind::Definition)
                {
                    definition = Some(index);
                }
            }
            (false, Kind::Definition) => definition = definition.or(Some(index)),
            _ => {}
        }
    };
    let text = text.expect("there is a paragraph");
    let start = shared.start(events[content].token);
    let last = events[events.len() - 1];
    let heading = shared.add(Token::new(
        Kind::SetextHeading,
        start,
        shared.end(last.token),
    ));
    let event = |enter, token| Event {
        enter,
        token,
        stream: last.stream,
    };
    shared.set(events[text].token, |token| {
        token.kind = Kind::SetextHeadingText
    });
    // Definitions before the text do not belong to the heading.
    if let Some(definition) = definition {
        let token = events[content].token;
        let end = shared.end(events[definition].token);
        events.insert(text, event(true, heading));
        events.insert(definition + 1, event(false, token));
        shared.set(token, |token| token.end = end);
    } else {
        events[content].token = heading;
    }
    events.push(event(false, heading));
}

pub async fn thematic_break(t: &Tokenizer) -> bool {
    t.enter(Kind::ThematicBreak);
    let marker = t.peek().await;
    let mut size = 0;
    loop {
        let code = t.peek().await;
        if code == marker {
            let sequence = t.enter(Kind::ThematicBreakSequence);
            t.consume_while(|code| code == marker).await;
            size += t.now().index - t.shared.start(sequence).index;
            t.exit();
            t.space(Kind::Whitespace, None).await;
        } else if size >= BREAK_MIN && code.ends_line() {
            t.exit();
            return true;
        } else {
            return false;
        }
    }
}
