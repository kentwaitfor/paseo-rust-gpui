//! Emphasis with `*` and `_`.

use std::rc::Rc;

use super::{
    code::Group,
    token::{Event, Kind, Point, Token, TokenId},
    tokenizer::{Shared, Tokenizer},
};

pub async fn sequence(t: &Tokenizer) -> bool {
    let previous = t.previous.get();
    let marker = t.peek().await;
    t.enter(Kind::AttentionSequence);
    let next = t.consume_while(|code| code == marker).await;
    let token = t.exit();
    let is_marker = |code: super::code::Code| matches!(code.ascii(), b'*' | b'_');
    let (before, after) = (previous.group(), next.group());
    let open = after == Group::Other
        || after == Group::Punctuation && before != Group::Other
        || is_marker(next);
    let close = before == Group::Other
        || before == Group::Punctuation && after != Group::Other
        || is_marker(previous);
    let is_star = marker.ascii() == b'*';
    t.shared.set(token, |token| {
        token.may_open = open && (is_star || before != Group::Other || !close);
        token.may_close = close && (is_star || after != Group::Other || !open);
    });
    true
}

/// How long a sequence of markers still is.
fn size(shared: &Shared, token: TokenId) -> usize {
    shared.get(token, |token| token.end.offset - token.start.offset)
}

fn moved(point: Point, by: isize) -> Point {
    Point {
        index: point.index.strict_add_signed(by),
        column: point.column.strict_add_signed(by),
        offset: point.offset.strict_add_signed(by),
        ..point
    }
}

/// Whether two sequences belong together.
fn fit(shared: &Shared, opening: Event, closing: Event) -> bool {
    let marker = |event: Event| {
        let start = shared.start(event.token);
        shared.codes(event.stream, start, moved(start, 1))
    };
    let is_opening = shared.get(opening.token, |token| {
        !opening.enter && token.kind == Kind::AttentionSequence && token.may_open
    });
    if !is_opening || marker(opening) != marker(closing) {
        return false;
    }
    let is_both = shared.get(opening.token, |token| token.may_close)
        || shared.get(closing.token, |token| token.may_open);
    let (first, second) = (size(shared, opening.token), size(shared, closing.token));
    !is_both || second.is_multiple_of(3) || !(first + second).is_multiple_of(3)
}

/// Makes emphasis of the sequences that belong together, and text of the others.
pub fn resolve(events: &mut Vec<Event>, shared: &Rc<Shared>) {
    let mut index = 0;
    while index < events.len() {
        let closing = events[index];
        let is_closing = closing.enter
            && shared.get(closing.token, |token| {
                token.kind == Kind::AttentionSequence && token.may_close
            });
        let opening = if is_closing {
            (0..index)
                .rev()
                .find(|&open| fit(shared, events[open], closing))
        } else {
            None
        };
        let Some(open) = opening else {
            index += 1;
            continue;
        };
        let opening = events[open];
        let is_strong = size(shared, opening.token) > 1 && size(shared, closing.token) > 1;
        let used = if is_strong { 2 } else { 1 };
        let [group, sequence, text] = if is_strong {
            [Kind::Strong, Kind::StrongSequence, Kind::StrongText]
        } else {
            [Kind::Emphasis, Kind::EmphasisSequence, Kind::EmphasisText]
        };
        let (inner_start, inner_end) = (shared.end(opening.token), shared.start(closing.token));
        let (outer_start, outer_end) = (moved(inner_start, -used), moved(inner_end, used));
        let add = |kind, start, end| shared.add(Token::new(kind, start, end));
        let group = add(group, outer_start, outer_end);
        let opening_sequence = add(sequence, outer_start, inner_start);
        let closing_sequence = add(sequence, inner_end, outer_end);
        let text = add(text, inner_start, inner_end);
        shared.set(opening.token, |token| token.end = outer_start);
        shared.set(closing.token, |token| token.start = outer_end);

        let event = |enter, token| Event {
            enter,
            token,
            stream: closing.stream,
        };
        let whole = |token| [event(true, token), event(false, token)];
        let mut next = Vec::new();
        if size(shared, opening.token) > 0 {
            next.extend(whole(opening.token));
        }
        next.push(event(true, group));
        next.extend(whole(opening_sequence));
        next.push(event(true, text));
        let mut inner = events[open + 1..index].to_vec();
        resolve_inside(&mut inner, shared);
        next.append(&mut inner);
        next.push(event(false, text));
        next.extend(whole(closing_sequence));
        next.push(event(false, group));
        let after = open - 1 + next.len();
        if size(shared, closing.token) > 0 {
            // What is left of it may close more.
            next.extend(whole(closing.token));
        }
        events.splice(open - 1..index + 2, next);
        index = after;
    }
    for event in events.iter() {
        shared.set(event.token, |token| {
            if token.kind == Kind::AttentionSequence {
                token.kind = Kind::Data;
            }
        });
    }
}

/// Resolves what is inside emphasis or a link.
pub fn resolve_inside(events: &mut Vec<Event>, shared: &Rc<Shared>) {
    resolve(events, shared);
    super::text::join_data(events, shared);
}
