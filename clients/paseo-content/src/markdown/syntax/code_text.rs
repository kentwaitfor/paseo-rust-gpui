//! Code between backticks.

use super::{
    token::{Event, Kind},
    tokenizer::{Shared, Tokenizer},
};

/// Whether a backtick can start code after what is before it: not after another one, unless that is escaped.
pub fn may_start(t: &Tokenizer) -> bool {
    t.previous.get().ascii() != b'`'
        || t.events
            .borrow()
            .last()
            .is_some_and(|&event| t.shared.kind(event) == Kind::CharacterEscape)
}

pub async fn code(t: &Tokenizer) -> bool {
    t.enter(Kind::CodeText);
    let is_tick = |code: super::code::Code| code.ascii() == b'`';
    let opening = t.enter(Kind::CodeTextSequence);
    t.consume_while(is_tick).await;
    let size = t.now().index - t.shared.start(opening).index;
    t.exit();
    loop {
        let code = t.peek().await;
        if code.is_end() {
            return false;
        }
        if code.is_line_ending() {
            t.mark(Kind::LineEnding);
            continue;
        }
        if code.ascii() == b' ' {
            t.mark(Kind::CodeTextSpace);
            continue;
        }
        let data = t.enter(Kind::CodeTextData);
        if is_tick(code) {
            t.consume_while(is_tick).await;
            if t.now().index - t.shared.start(data).index == size {
                t.shared
                    .set(data, |token| token.kind = Kind::CodeTextSequence);
                t.exit();
                t.exit();
                return true;
            }
        }
        t.consume_while(|code| !is_tick(code) && code.ascii() != b' ' && !code.is_line_ending())
            .await;
        t.exit();
    }
}

/// Takes a space from both ends if there is more than spaces, and joins the data of each line.
pub fn resolve(events: &mut Vec<Event>, from: usize, shared: &Shared) {
    let kind = |event: Event| shared.kind(event);
    let set = |event: Event, new: Kind| shared.set(event.token, |token| token.kind = new);
    let mut first = from + 3;
    let mut last = events.len() - 4;
    let is_space = |event| matches!(kind(event), Kind::LineEnding | Kind::CodeTextSpace);
    if is_space(events[first])
        && is_space(events[last])
        && (first + 1..last).any(|index| kind(events[index]) == Kind::CodeTextData)
    {
        set(events[first], Kind::CodeTextPadding);
        set(events[last], Kind::CodeTextPadding);
        first += 2;
        last -= 2;
    }
    let mut joined: Vec<Event> = Vec::new();
    let mut is_open = false;
    for &event in &events[first..=last] {
        if kind(event) == Kind::LineEnding {
            is_open = false;
            joined.push(event);
        } else if !is_open {
            set(event, Kind::CodeTextData);
            is_open = true;
            joined.push(event);
            joined.push(Event {
                enter: false,
                ..event
            });
        } else if !event.enter {
            let end = shared.end(event.token);
            let data = joined.last().expect("data was entered").token;
            shared.set(data, |token| token.end = end);
        }
    }
    events.splice(first..=last, joined);
}
