//! Reads the inside of tokens that were left for a tokenizer of their own, and puts what it finds in their place.

use std::{collections::HashMap, rc::Rc};

use super::{
    code::Code,
    token::{Event, Kind},
    tokenizer::{Shared, Tokenizer},
};

/// Events of which many are replaced from the start to the end, so there is a gap where that happens.
struct Buffer {
    before: Vec<Event>,
    /// Backwards.
    after: Vec<Event>,
}

impl Buffer {
    fn len(&self) -> usize {
        self.before.len() + self.after.len()
    }

    fn get(&self, index: usize) -> Event {
        self.before
            .get(index)
            .copied()
            .unwrap_or_else(|| self.after[self.len() - 1 - index])
    }

    /// Replaces some events with others.
    fn splice(&mut self, at: usize, removed: usize, added: &[Event]) {
        while self.before.len() > at {
            self.after.extend(self.before.pop());
        }
        while self.before.len() < at {
            self.before.extend(self.after.pop());
        }
        self.after.truncate(self.after.len() - removed);
        self.before.extend_from_slice(added);
    }

    fn into_events(mut self) -> Vec<Event> {
        self.before.extend(self.after.into_iter().rev());
        self.before
    }
}

/// Reads the inside of all tokens until nothing is left to read.
pub fn resolve_fully(events: &mut Vec<Event>, shared: &Rc<Shared>) {
    while resolve(events, shared) {}
}

/// Reads one more level. Says whether there was one.
pub fn resolve(events: &mut Vec<Event>, shared: &Rc<Shared>) -> bool {
    let mut buffer = Buffer {
        before: Vec::new(),
        after: std::mem::take(events),
    };
    buffer.after.reverse();
    // The events that were just put in are for the next time.
    let mut jumps = HashMap::new();
    let mut found = false;
    let mut index = 0;
    while index < buffer.len() {
        while let Some(&to) = jumps.get(&index) {
            index = to;
        }
        if index >= buffer.len() {
            break;
        }
        let event = buffer.get(index);
        if event.enter {
            if matches!(shared.kind(event), Kind::Chunk(_)) {
                read(&mut buffer, index, &mut jumps, shared);
                index = jumps[&index];
                found = true;
            }
        } else if shared.get(event.token, |token| token.container) {
            end_before_blank_lines(&mut buffer, index, shared);
        }
        index += 1;
    }
    *events = buffer.into_events();
    found
}

/// Lets a quote or list end before the blank lines at its end.
fn end_before_blank_lines(buffer: &mut Buffer, index: usize, shared: &Shared) {
    let mut line = None;
    for other in (0..index).rev() {
        let event = buffer.get(other);
        match shared.kind(event) {
            Kind::LineEnding | Kind::LineEndingBlank => {
                if event.enter {
                    if let Some(line) = line {
                        shared.set(buffer.get(line).token, |token| {
                            token.kind = Kind::LineEndingBlank
                        });
                    }
                    shared.set(event.token, |token| token.kind = Kind::LineEnding);
                    line = Some(other);
                }
            }
            Kind::LinePrefix | Kind::ListItemIndent => {}
            _ => break,
        }
    }
    let Some(line) = line.filter(|&line| line > 0) else {
        return;
    };
    let exit = buffer.get(index);
    let end = shared.start(buffer.get(line).token);
    shared.set(exit.token, |token| token.end = end);
    let moved: Vec<Event> = std::iter::once(exit)
        .chain((line..index).map(|other| buffer.get(other)))
        .collect();
    buffer.splice(line, index - line + 1, &moved);
}

/// Reads the inside of a token and of those that it goes on in.
fn read(buffer: &mut Buffer, index: usize, jumps: &mut HashMap<usize, usize>, shared: &Rc<Shared>) {
    let Event {
        token: first,
        stream,
        ..
    } = buffer.get(index);
    let Kind::Chunk(inside) = shared.kind(buffer.get(index)) else {
        return;
    };
    let is_read = shared.get(first, |token| token.tokenizer.clone());
    let tokenizer = is_read
        .clone()
        .unwrap_or_else(|| Tokenizer::new(shared, Some(inside), shared.start(first)));
    let mut chunks = Vec::new();
    let mut position = index;
    let mut current = Some(first);
    while let Some(token) = current {
        while buffer.get(position).token != token {
            position += 1;
        }
        chunks.push((position, token));
        let (start, end, next) = shared.get(token, |token| (token.start, token.end, token.next));
        if is_read.is_none() {
            let mut codes = shared.codes(stream, start, end);
            if next.is_none() {
                codes.push(Code::End);
            }
            if token != first {
                tokenizer.define_skip(start);
            }
            tokenizer.write(&codes);
        }
        current = next;
        position += 1;
    }

    // Each line's events go to the place of its token, so that the marks of quotes stay between them.
    let events = tokenizer.events.take();
    let mut breaks = vec![0];
    for (index, pair) in events.windows(2).enumerate() {
        let [enter, exit] = pair else { continue };
        if enter.enter && !exit.enter && shared.kind(*enter) == shared.kind(*exit) {
            let (start, end) = shared.get(exit.token, |token| (token.start.line, token.end.line));
            if start != end {
                breaks.push(index + 2);
            }
        }
    }
    breaks.truncate(chunks.len());
    for &(_, token) in &chunks {
        shared.set(token, |token| token.tokenizer = None);
    }
    breaks.push(events.len());
    let mut placed = Vec::new();
    for (&(position, _), range) in chunks.iter().zip(breaks.windows(2)).rev() {
        let slice = &events[range[0]..range[1]];
        buffer.splice(position, 2, slice);
        placed.push((position, slice.len()));
    }
    let mut moved = 0isize;
    for (position, size) in placed.into_iter().rev() {
        let start = position.strict_add_signed(moved);
        // An empty line leaves nothing, and then the event after it is the last one that was looked at.
        jumps.insert(start, (start + size).wrapping_sub(1));
        moved += size as isize - 2;
    }
}
