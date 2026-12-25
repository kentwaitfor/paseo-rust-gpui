//! Text inside a block, or in an address, title or label.

use super::{
    code::Code,
    code_text,
    constructs::{Construct, Field},
    token::{Event, Kind, Token},
    tokenizer::{Shared, Tokenizer},
};

const BREAK_MIN: usize = 2;

pub async fn read(t: &Tokenizer, field: Field) {
    let may_start = |code: Code| {
        code.is_end()
            || field
                .constructs(code)
                .iter()
                .any(|&construct| construct != Construct::CodeText || code_text::may_start(t))
    };
    loop {
        let code = t.peek().await;
        if may_start(code) && t.attempt_any(field).await {
            continue;
        }
        if code.is_end() {
            t.consume();
            return;
        }
        t.enter(Kind::Data);
        t.consume();
        t.consume_while(|code| !may_start(code)).await;
        t.exit();
    }
}

pub async fn line_ending(t: &Tokenizer) -> bool {
    t.mark(Kind::LineEnding);
    t.space(Kind::LinePrefix, None).await;
    true
}

/// Makes one token of data that follows on data.
pub fn join_data(events: &mut Vec<Event>, shared: &Shared) {
    let mut joined: Vec<Event> = Vec::with_capacity(events.len());
    for &event in events.iter() {
        if event.enter
            && shared.kind(event) == Kind::Data
            && let Some(&before) = joined.last()
            && shared.kind(before) == Kind::Data
        {
            continue;
        }
        if !event.enter
            && shared.kind(event) == Kind::Data
            && let Some(before) = joined.last()
            && !before.enter
        {
            let end = shared.end(event.token);
            shared.set(before.token, |token| token.end = end);
            continue;
        }
        joined.push(event);
    }
    *events = joined;
}

/// Takes the spaces at the end of lines out of the text.
pub fn split_line_suffixes(events: &mut Vec<Event>, shared: &Shared) {
    let mut index = 1;
    while index <= events.len() {
        let is_last = index == events.len();
        let event = events[index - 1];
        if (is_last || shared.kind(events[index]) == Kind::LineEnding)
            && shared.kind(event) == Kind::Data
        {
            let (start, end) = (shared.start(event.token), shared.end(event.token));
            let codes = shared.codes(event.stream, start, end);
            let suffix = codes.iter().rev().take_while(|code| code.is_space());
            let columns = suffix.clone().count();
            let size: usize = suffix.clone().map(|code| code.size()).sum();
            if size > 0 {
                let has_tabs = suffix.clone().any(|&code| code == Code::Tab);
                let kind = if is_last || has_tabs || size < BREAK_MIN {
                    Kind::LineSuffix
                } else {
                    Kind::HardBreakTrailing
                };
                let mut middle = end;
                middle.index -= columns;
                middle.column -= size;
                middle.offset -= size;
                if start.offset == middle.offset {
                    shared.set(event.token, |token| *token = Token::new(kind, middle, end));
                } else {
                    shared.set(event.token, |token| token.end = middle);
                    let token = shared.add(Token::new(kind, middle, end));
                    let event = |enter| Event {
                        enter,
                        token,
                        stream: event.stream,
                    };
                    events.splice(index..index, [event(true), event(false)]);
                    index += 2;
                }
            }
            index += 1;
        }
        index += 1;
    }
}
