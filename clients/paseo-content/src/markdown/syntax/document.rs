//! Quotes and lists, and the lines that go to the blocks in them.

use std::{cell::Cell, rc::Rc};

use super::{
    code::Code,
    constructs::{Construct, Field},
    token::{Inside, Kind, Point, TokenId},
    tokenizer::Tokenizer,
};

/// Lines that are indented further are code.
pub const TAB_SIZE: usize = 4;
/// The number of a list item may not be longer.
const NUMBER_MAX: usize = 9;

/// What a quote or list item knows from one line to the next.
#[derive(Default)]
pub struct Container {
    list: Cell<Option<Kind>>,
    marker: Cell<Option<Code>>,
    size: Cell<usize>,
    open: Cell<bool>,
    initial_blank_line: Cell<bool>,
    further_blank_lines: Cell<bool>,
    /// The blocks in it end before this line.
    close_flow: Cell<bool>,
}

struct Document<'a> {
    t: &'a Tokenizer,
    containers: Vec<(Construct, Rc<Container>)>,
    /// How many of them go on in this line.
    continued: usize,
    /// Reads the blocks of the innermost container.
    flow: Option<Rc<Tokenizer>>,
    chunk: Option<TokenId>,
    line_start: usize,
}

pub async fn read(t: &Tokenizer) {
    let mut document = Document {
        t,
        containers: Vec::new(),
        continued: 0,
        flow: None,
        chunk: None,
        line_start: 0,
    };
    while document.line().await {}
}

impl Document<'_> {
    /// Whether there are more lines.
    async fn line(&mut self) -> bool {
        self.continue_containers().await;
        self.start_containers().await;
        let t = self.t;
        if t.peek().await.is_end() {
            self.close_flow();
            self.exit_containers(0);
            t.consume();
            return false;
        }
        let flow = self
            .flow
            .get_or_insert_with(|| Tokenizer::new(&t.shared, Some(Inside::Flow), t.now()))
            .clone();
        let chunk = t.enter(Kind::Chunk(Inside::Flow));
        t.shared
            .set(chunk, |token| token.tokenizer = Some(flow.clone()));
        let end = t.consume_while(|code| !code.is_line_ending()).await;
        if end.is_line_ending() {
            t.consume();
        }
        t.exit();
        self.write(&flow, chunk, end.is_end());
        if end.is_end() {
            self.exit_containers(0);
            t.consume();
            return false;
        }
        self.continued = 0;
        t.interrupt.set(false);
        true
    }

    async fn continue_containers(&mut self) {
        while let Some((construct, container)) = self.containers.get(self.continued) {
            self.t.container.replace(container.clone());
            let continuation = match construct {
                Construct::Quote => Construct::QuoteContinuation,
                _ => Construct::ListContinuation,
            };
            if !self.t.attempt(continuation).await {
                return;
            }
            self.continued += 1;
            // The block ends without a blank line, and with it the containers that did not go on.
            if self.t.container.borrow().close_flow.replace(false) {
                self.close_flow();
                self.exit_containers_before(self.last_chunk(0));
                return;
            }
        }
    }

    async fn start_containers(&mut self) {
        let t = self.t;
        let mut started = true;
        if self.continued == self.containers.len() {
            match &self.flow {
                None => started = false,
                Some(flow) => {
                    let current = flow.current.get();
                    if current.is_some_and(Construct::is_concrete) {
                        return;
                    }
                    t.interrupt.set(current.is_some());
                }
            }
        }
        if started {
            t.container.take();
            if !t.check(Construct::Container).await {
                t.shared
                    .set_lazy(t.now().line, self.continued != self.containers.len());
                self.line_start = t.now().offset;
                return;
            }
            self.close_flow();
            self.exit_containers(self.continued);
        }
        loop {
            t.container.take();
            if !t.attempt(Construct::Container).await {
                return;
            }
            self.continued += 1;
            let construct = t.current.get().expect("the container was just read");
            self.containers
                .push((construct, t.container.borrow().clone()));
        }
    }

    fn write(&mut self, flow: &Tokenizer, chunk: TokenId, is_end: bool) {
        let shared = &self.t.shared;
        let (start, end) = (shared.start(chunk), shared.end(chunk));
        let mut codes = shared.codes(self.t.stream, start, end);
        if is_end {
            codes.push(Code::End);
        }
        if let Some(previous) = self.chunk.replace(chunk) {
            shared.set(previous, |token| token.next = Some(chunk));
        }
        flow.define_skip(start);
        flow.write(&codes);

        // A line without the marks of its containers only belongs to them if it goes on with a paragraph.
        if shared.is_lazy(start.line) {
            let goes_on = flow.events.borrow().iter().any(|event| {
                shared.get(event.token, |token| {
                    token.start.offset < self.line_start
                        && (!token.left || token.end.offset > self.line_start)
                })
            });
            if !goes_on {
                self.exit_containers_before(self.last_chunk(1));
            }
        }
    }

    /// Where the last line for the blocks ended, or an earlier one.
    fn last_chunk(&self, skip: usize) -> usize {
        let events = self.t.events.borrow();
        let is_chunk = |index: &usize| {
            !events[*index].enter && self.t.shared.kind(events[*index]) == Kind::Chunk(Inside::Flow)
        };
        (0..events.len())
            .rev()
            .filter(is_chunk)
            .nth(skip)
            .expect("there was a line before")
    }

    /// Leaves the containers that did not go on, as if that had been done right after an earlier line.
    fn exit_containers_before(&mut self, chunk: usize) {
        let t = self.t;
        let before = t.events.borrow().len();
        self.exit_containers(self.continued);
        let mut events = t.events.borrow_mut();
        let end: Point = t.shared.end(events[chunk].token);
        for event in &events[before..] {
            t.shared.set(event.token, |token| token.end = end);
        }
        let exits = events.split_off(before);
        events.splice(chunk + 1..chunk + 1, exits);
    }

    fn exit_containers(&mut self, size: usize) {
        while self.containers.len() > size {
            let (_, container) = self.containers.pop().expect("there are more containers");
            self.t.container.replace(container);
            self.t.exit();
        }
    }

    fn close_flow(&mut self) {
        if let Some(flow) = self.flow.take() {
            flow.write(&[Code::End]);
            self.chunk = None;
            self.t.container.borrow().close_flow.set(false);
        }
    }
}

fn state(t: &Tokenizer) -> Rc<Container> {
    t.container.borrow().clone()
}

pub async fn container(t: &Tokenizer) -> bool {
    t.space(Kind::LinePrefix, Some(TAB_SIZE - 1)).await;
    t.attempt_any(Field::Document).await
}

pub async fn quote(t: &Tokenizer) -> bool {
    if t.peek().await.ascii() != b'>' {
        return false;
    }
    if !state(t).open.replace(true) {
        let quote = t.enter(Kind::BlockQuote);
        t.shared.set(quote, |token| token.container = true);
    }
    t.enter(Kind::BlockQuotePrefix);
    t.mark(Kind::BlockQuoteMarker);
    if t.peek().await.is_space() {
        t.mark(Kind::BlockQuotePrefixWhitespace);
    }
    t.exit();
    true
}

pub async fn quote_continuation(t: &Tokenizer) -> bool {
    t.space(Kind::LinePrefix, Some(TAB_SIZE - 1)).await;
    t.attempt(Construct::Quote).await
}

pub async fn list(t: &Tokenizer, interrupt: bool) -> bool {
    let mut indent = t.size_before(Kind::LinePrefix);
    let state = state(t);
    let code = t.peek().await;
    let kind = state.list.get().unwrap_or(match code.ascii() {
        b'*' | b'+' | b'-' => Kind::ListUnordered,
        _ => Kind::ListOrdered,
    });
    let fits = match kind {
        Kind::ListUnordered => state.marker.get().is_none_or(|marker| marker == code),
        _ => code.is_digit(),
    };
    if !fits {
        return false;
    }
    if state.list.get().is_none() {
        state.list.set(Some(kind));
        let list = t.enter(kind);
        t.shared.set(list, |token| token.container = true);
    }
    let prefix;
    if kind == Kind::ListUnordered {
        prefix = t.enter(Kind::ListItemPrefix);
        if matches!(code.ascii(), b'*' | b'-') && t.check(Construct::ThematicBreak).await {
            return false;
        }
    } else {
        if interrupt && code.ascii() != b'1' {
            return false;
        }
        prefix = t.enter(Kind::ListItemPrefix);
        t.enter(Kind::ListItemValue);
        let mut size = 0;
        let marker = loop {
            let code = t.peek().await;
            if !code.is_digit() || size == NUMBER_MAX {
                break code;
            }
            t.consume();
            size += 1;
        };
        let fits = match state.marker.get() {
            Some(before) => marker == before,
            None => matches!(marker.ascii(), b')' | b'.'),
        };
        if (interrupt && size > 1) || !fits {
            return false;
        }
        t.exit();
    }
    let marker = t.peek().await;
    t.mark(Kind::ListItemMarker);
    state.marker.set(Some(state.marker.get().unwrap_or(marker)));
    if t.check(Construct::BlankLine).await {
        if interrupt {
            return false;
        }
        state.initial_blank_line.set(true);
        indent += 1;
    } else if !t.attempt(Construct::ListSpace).await {
        if !t.peek().await.is_space() {
            return false;
        }
        t.mark(Kind::ListItemPrefixWhitespace);
        t.peek().await;
    }
    t.exit();
    let size = t
        .shared
        .get(prefix, |token| token.end.index - token.start.index);
    state.size.set(indent + size);
    true
}

/// The spaces after the mark of an item, if they are not so many that code follows.
pub async fn list_space(t: &Tokenizer) -> bool {
    t.space(Kind::ListItemPrefixWhitespace, Some(TAB_SIZE))
        .await;
    !t.peek().await.is_space() && t.size_before(Kind::ListItemPrefixWhitespace) > 0
}

pub async fn list_continuation(t: &Tokenizer) -> bool {
    let state = state(t);
    state.close_flow.set(false);
    if t.check(Construct::BlankLine).await {
        state
            .further_blank_lines
            .set(state.further_blank_lines.get() || state.initial_blank_line.get());
        t.space(Kind::ListItemIndent, Some(state.size.get())).await;
        return true;
    }
    let after_blank_lines = state.further_blank_lines.replace(false);
    state.initial_blank_line.set(false);
    if !after_blank_lines && t.peek().await.is_space() && t.attempt(Construct::ListIndent).await {
        return true;
    }
    // The next item, maybe.
    state.close_flow.set(true);
    t.interrupt.set(false);
    t.space(Kind::LinePrefix, Some(TAB_SIZE - 1)).await;
    t.attempt(Construct::List).await
}

pub async fn list_indent(t: &Tokenizer) -> bool {
    let size = state(t).size.get();
    t.space(Kind::ListItemIndent, Some(size)).await;
    t.size_before(Kind::ListItemIndent) == size
}
