//! Links and images.

use std::rc::Rc;

use super::{
    attention,
    constructs::Construct,
    definition::{Address, Label, Title, address, label, normalize, title_string, whitespace},
    token::{Event, Kind, Token},
    tokenizer::{Shared, Tokenizer},
};

/// How deep parentheses in an address may be.
const PARENTHESES_MAX: usize = 32;

pub async fn start_image(t: &Tokenizer) -> bool {
    t.enter(Kind::LabelImage);
    t.mark(Kind::LabelImageMarker);
    if t.peek().await.ascii() != b'[' {
        return false;
    }
    t.mark(Kind::LabelMarker);
    t.exit();
    true
}

pub async fn start_link(t: &Tokenizer) -> bool {
    t.enter(Kind::LabelLink);
    t.mark(Kind::LabelMarker);
    t.exit();
    true
}

pub async fn end(t: &Tokenizer) -> bool {
    let is_start = |event: &&Event| {
        t.shared.get(event.token, |token| {
            matches!(token.kind, Kind::LabelImage | Kind::LabelLink) && !token.balanced
        })
    };
    let Some(start) = t
        .events
        .borrow()
        .iter()
        .rev()
        .find(is_start)
        .map(|event| event.token)
    else {
        return false;
    };
    let is_found = !t.shared.get(start, |token| token.inactive) && {
        let is_defined = t
            .shared
            .is_defined(&normalize(&t.text_since(t.shared.end(start))));
        t.enter(Kind::LabelEnd);
        t.mark(Kind::LabelMarker);
        t.exit();
        match t.peek().await.ascii() {
            b'(' => t.attempt(Construct::Resource).await || is_defined,
            b'[' => {
                t.attempt(Construct::ReferenceFull).await
                    || is_defined && t.attempt(Construct::ReferenceCollapsed).await
            }
            _ => is_defined,
        }
    };
    if !is_found {
        t.shared.set(start, |token| token.balanced = true);
    }
    is_found
}

/// `(address "title")`.
pub async fn resource(t: &Tokenizer) -> bool {
    t.enter(Kind::Resource);
    t.mark(Kind::ResourceMarker);
    whitespace(t).await;
    if t.peek().await.ascii() != b')' {
        if !address(t, Address::Resource, PARENTHESES_MAX).await {
            return false;
        }
        if t.peek().await.is_line_ending_or_space() {
            whitespace(t).await;
            if matches!(t.peek().await.ascii(), b'"' | b'\'' | b'(') {
                if !title_string(t, Title::Resource).await {
                    return false;
                }
                whitespace(t).await;
            }
        }
    }
    if t.peek().await.ascii() != b')' {
        return false;
    }
    t.mark(Kind::ResourceMarker);
    t.exit();
    true
}

/// `[label]` after the text of a link.
pub async fn reference_full(t: &Tokenizer) -> bool {
    let start = t.now();
    label(t, Label::Reference).await && {
        let text = t.text_since(start);
        t.shared.is_defined(&normalize(&text[1..text.len() - 1]))
    }
}

/// `[]` after the text of a link.
pub async fn reference_collapsed(t: &Tokenizer) -> bool {
    t.enter(Kind::Reference);
    t.mark(Kind::ReferenceMarker);
    if t.peek().await.ascii() != b']' {
        return false;
    }
    t.mark(Kind::ReferenceMarker);
    t.exit();
    true
}

/// Makes a link or image of what is between the last start and the end that was just read.
pub fn resolve_end(events: &mut Vec<Event>, shared: &Rc<Shared>) {
    let kind = |event: Event| shared.kind(event);
    let close = events
        .iter()
        .rposition(|&event| kind(event) == Kind::LabelEnd)
        .expect("the end was just read");
    let is_start = |index: &usize| {
        let event = events[*index];
        event.enter
            && shared.get(event.token, |token| {
                matches!(token.kind, Kind::LabelImage | Kind::LabelLink) && !token.balanced
            })
    };
    let open = (0..close)
        .rev()
        .find(is_start)
        .expect("the end has a start");
    let is_link = kind(events[open]) == Kind::LabelLink;
    // No links in links.
    if is_link {
        for &event in events[..open].iter().rev() {
            let (kind, inactive) = shared.get(event.token, |token| (token.kind, token.inactive));
            if kind == Kind::Link || kind == Kind::LabelLink && inactive {
                break;
            }
            if event.enter && kind == Kind::LabelLink {
                shared.set(event.token, |token| token.inactive = true);
            }
        }
    }
    let offset = if is_link { 0 } else { 2 };
    let stream = events[open].stream;
    let start = shared.start(events[open].token);
    let last = shared.end(events[events.len() - 1].token);
    let add = |kind, start, end| shared.add(Token::new(kind, start, end));
    let group = add(if is_link { Kind::Link } else { Kind::Image }, start, last);
    let label = add(Kind::Label, start, shared.end(events[close].token));
    let text = add(
        Kind::LabelText,
        shared.end(events[open + offset + 2].token),
        shared.start(events[close - 2].token),
    );
    let event = |enter, token| Event {
        enter,
        token,
        stream,
    };
    let mut media = vec![event(true, group), event(true, label)];
    media.extend_from_slice(&events[open + 1..open + offset + 3]);
    media.push(event(true, text));
    // Without the token around the start, and with nothing if the label is empty.
    let mut inner = events
        .get(open + offset + 4..close - 3)
        .map(<[Event]>::to_vec)
        .unwrap_or_default();
    attention::resolve_inside(&mut inner, shared);
    media.append(&mut inner);
    media.push(event(false, text));
    media.extend_from_slice(&events[close - 2..close]);
    media.push(event(false, label));
    media.extend_from_slice(&events[close + 1..]);
    media.push(event(false, group));
    events.splice(open.., media);
}

/// Makes text of the starts and ends that belong to no link.
pub fn resolve_unused(events: &mut Vec<Event>, shared: &Shared) {
    let mut index = 0;
    let mut kept = Vec::with_capacity(events.len());
    while index < events.len() {
        let event = events[index];
        kept.push(event);
        let skipped = match shared.kind(event) {
            Kind::LabelImage => 4,
            Kind::LabelLink | Kind::LabelEnd => 2,
            _ => 0,
        };
        if skipped > 0 {
            shared.set(event.token, |token| token.kind = Kind::Data);
            index += skipped;
        }
        index += 1;
    }
    *events = kept;
}
