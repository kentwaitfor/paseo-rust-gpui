//! Reads codes one at a time, tries constructs on them, and takes back what a failed one did.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    future::{Future, poll_fn},
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use super::{
    Extensions,
    code::{Code, text},
    constructs::{Construct, Field},
    document::Container,
    token::{Event, Inside, Kind, Point, StreamId, Token, TokenId},
};

type Stream = Rc<RefCell<Vec<Code>>>;

/// What the tokenizers of one text have in common.
pub struct Shared {
    pub extensions: Extensions,
    tokens: RefCell<Vec<Token>>,
    streams: RefCell<Vec<Stream>>,
    /// The labels of definitions so far.
    defined: RefCell<HashSet<String>>,
    /// Lines that go on with a paragraph without the marks of its quotes and lists.
    lazy: RefCell<HashSet<usize>>,
}

impl Shared {
    pub fn new(extensions: Extensions) -> Rc<Self> {
        Rc::new(Self {
            extensions,
            tokens: RefCell::default(),
            streams: RefCell::default(),
            defined: RefCell::default(),
            lazy: RefCell::default(),
        })
    }

    pub fn add(&self, token: Token) -> TokenId {
        let mut tokens = self.tokens.borrow_mut();
        tokens.push(token);
        TokenId(tokens.len() - 1)
    }

    pub fn get<T>(&self, token: TokenId, read: impl FnOnce(&Token) -> T) -> T {
        read(&self.tokens.borrow()[token.0])
    }

    pub fn set(&self, token: TokenId, change: impl FnOnce(&mut Token)) {
        change(&mut self.tokens.borrow_mut()[token.0]);
    }

    pub fn kind(&self, event: Event) -> Kind {
        self.get(event.token, |token| token.kind)
    }

    pub fn start(&self, token: TokenId) -> Point {
        self.get(token, |token| token.start)
    }

    pub fn end(&self, token: TokenId) -> Point {
        self.get(token, |token| token.end)
    }

    /// Where the event is: the start of a token that it enters, or the end of one that it leaves.
    pub fn point(&self, event: Event) -> Point {
        self.get(event.token, |token| {
            if event.enter { token.start } else { token.end }
        })
    }

    pub fn codes(&self, stream: StreamId, start: Point, end: Point) -> Vec<Code> {
        self.streams.borrow()[stream.0].borrow()[start.index..end.index].to_vec()
    }

    pub fn text(&self, event: Event) -> String {
        self.text_between(event.stream, self.start(event.token), self.end(event.token))
    }

    fn text_between(&self, stream: StreamId, start: Point, end: Point) -> String {
        text(&self.streams.borrow()[stream.0].borrow()[start.index..end.index])
    }

    pub fn is_lazy(&self, line: usize) -> bool {
        self.lazy.borrow().contains(&line)
    }

    pub fn set_lazy(&self, line: usize, lazy: bool) {
        let mut lines = self.lazy.borrow_mut();
        if lazy {
            lines.insert(line);
        } else {
            lines.remove(&line);
        }
    }

    pub fn define(&self, label: String) {
        self.defined.borrow_mut().insert(label);
    }

    pub fn is_defined(&self, label: &str) -> bool {
        self.defined.borrow().contains(label)
    }
}

/// How constructs change what was found when it is complete.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Resolver {
    Text,
    String,
    Attention,
    Label,
    Table,
}

type Reading = Pin<Box<dyn Future<Output = ()>>>;

/// Reads one level of the text: the quotes and lists of the document, the blocks in them, or the text of a block.
///
/// The blocks of a quote get their lines one by one, and the marks at the start of the next line depend on what was
/// read so far. So reading stops where the codes end, and goes on when there are more. Rust's `async` keeps the
/// place: the only thing that ever waits is `peek`.
pub struct Tokenizer {
    pub shared: Rc<Shared>,
    pub stream: StreamId,
    codes: Stream,
    point: Cell<Point>,
    pub previous: Cell<Code>,
    /// The construct that is being read, or was read last on this line.
    pub current: Cell<Option<Construct>>,
    pub events: RefCell<Vec<Event>>,
    open: RefCell<Vec<TokenId>>,
    /// The columns where lines start, after the marks of quotes and lists.
    columns: RefCell<HashMap<usize, usize>>,
    resolvers: RefCell<Vec<Resolver>>,
    /// Whether what is read must be able to end a paragraph.
    pub interrupt: Cell<bool>,
    pub container: RefCell<Rc<Container>>,
    reading: RefCell<Option<Reading>>,
}

struct Before {
    point: Point,
    previous: Code,
    current: Option<Construct>,
    events: usize,
    open: Vec<TokenId>,
}

impl Tokenizer {
    pub fn new(shared: &Rc<Shared>, inside: Option<Inside>, from: Point) -> Rc<Self> {
        let codes = Stream::default();
        let stream = {
            let mut streams = shared.streams.borrow_mut();
            streams.push(codes.clone());
            StreamId(streams.len() - 1)
        };
        let tokenizer = Rc::new(Self {
            shared: shared.clone(),
            stream,
            codes,
            point: Cell::new(Point { index: 0, ..from }),
            previous: Cell::new(Code::End),
            current: Cell::new(None),
            events: RefCell::default(),
            open: RefCell::default(),
            columns: RefCell::default(),
            resolvers: RefCell::new(match inside {
                Some(Inside::Text) => vec![Resolver::Text],
                Some(Inside::String) => vec![Resolver::String],
                _ => Vec::new(),
            }),
            interrupt: Cell::new(false),
            container: RefCell::default(),
            reading: RefCell::new(None),
        });
        // It holds on to itself until it has read the end.
        let itself = tokenizer.clone();
        *tokenizer.reading.borrow_mut() = Some(Box::pin(async move {
            match inside {
                None => super::document::read(&itself).await,
                Some(Inside::Flow) => super::flow::read(&itself).await,
                Some(Inside::Content) => super::content::read(&itself).await,
                Some(Inside::Text) => super::text::read(&itself, Field::Text).await,
                Some(Inside::String) => super::text::read(&itself, Field::String).await,
            }
        }));
        tokenizer
    }

    /// Reads on as far as these codes go.
    pub fn write(&self, codes: &[Code]) {
        self.codes.borrow_mut().extend_from_slice(codes);
        let reading = self.reading.borrow_mut().take();
        if let Some(mut reading) = reading {
            match reading
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
            {
                Poll::Pending => *self.reading.borrow_mut() = Some(reading),
                Poll::Ready(()) => {
                    let resolvers = self.resolvers.take();
                    super::constructs::resolve_all(
                        &resolvers,
                        &mut self.events.borrow_mut(),
                        &self.shared,
                    );
                }
            }
        }
    }

    /// The next code, once there is one.
    pub fn peek(&self) -> impl Future<Output = Code> {
        poll_fn(|_| {
            self.codes
                .borrow()
                .get(self.point.get().index)
                .map_or(Poll::Pending, |&code| Poll::Ready(code))
        })
    }

    /// Goes past the next code.
    pub fn consume(&self) {
        let mut point = self.point.get();
        let code = self.codes.borrow()[point.index];
        point.index += 1;
        point.offset += code.size();
        if code.is_line_ending() {
            point.line += 1;
            point.column = 1;
        } else {
            point.column += code.size();
        }
        self.point.set(point);
        if code.is_line_ending() {
            self.skip_marks();
        }
        self.previous.set(code);
    }

    /// Goes past codes for as long as `wanted` says so, and gives the first other one.
    pub async fn consume_while(&self, wanted: impl Fn(Code) -> bool) -> Code {
        loop {
            let code = self.peek().await;
            if code.is_end() || !wanted(code) {
                return code;
            }
            self.consume();
        }
    }

    pub fn now(&self) -> Point {
        self.point.get()
    }

    /// Says where a line starts for this tokenizer.
    pub fn define_skip(&self, start: Point) {
        self.columns.borrow_mut().insert(start.line, start.column);
        self.skip_marks();
    }

    fn skip_marks(&self) {
        let mut point = self.point.get();
        if point.column < 2
            && let Some(&column) = self.columns.borrow().get(&point.line)
        {
            point.column = column;
            point.offset += column - 1;
            self.point.set(point);
        }
    }

    pub fn enter(&self, kind: Kind) -> TokenId {
        let now = self.now();
        let token = self.shared.add(Token {
            left: false,
            ..Token::new(kind, now, now)
        });
        self.events.borrow_mut().push(Event {
            enter: true,
            token,
            stream: self.stream,
        });
        self.open.borrow_mut().push(token);
        token
    }

    /// Leaves the token that was entered last.
    pub fn exit(&self) -> TokenId {
        let token = self.open.borrow_mut().pop().expect("a token is open");
        let now = self.now();
        self.shared.set(token, |token| {
            token.end = now;
            token.left = true;
        });
        self.events.borrow_mut().push(Event {
            enter: false,
            token,
            stream: self.stream,
        });
        token
    }

    /// One code that is a token of its own.
    pub fn mark(&self, kind: Kind) {
        self.enter(kind);
        self.consume();
        self.exit();
    }

    /// Spaces and tabs, if there are any, up to a size.
    pub async fn space(&self, kind: Kind, limit: Option<usize>) {
        if !self.peek().await.is_space() {
            return;
        }
        self.enter(kind);
        let mut size = 0;
        while self.peek().await.is_space() && limit.is_none_or(|limit| size < limit) {
            self.consume();
            size += 1;
        }
        self.exit();
    }

    /// How many columns the last token has if it is of this kind, or 0.
    pub fn size_before(&self, kind: Kind) -> usize {
        self.events.borrow().last().map_or(0, |event| {
            self.shared.get(event.token, |token| {
                if token.kind == kind {
                    token.end.index - token.start.index
                } else {
                    0
                }
            })
        })
    }

    pub fn is_lazy_line(&self) -> bool {
        self.shared.is_lazy(self.now().line)
    }

    /// The text since a place.
    pub fn text_since(&self, start: Point) -> String {
        self.shared.text_between(self.stream, start, self.now())
    }

    pub fn text_of(&self, token: TokenId) -> String {
        self.shared.text(Event {
            enter: true,
            token,
            stream: self.stream,
        })
    }

    fn store(&self) -> Before {
        Before {
            point: self.now(),
            previous: self.previous.get(),
            current: self.current.get(),
            events: self.events.borrow().len(),
            open: self.open.borrow().clone(),
        }
    }

    fn restore(&self, before: Before) {
        self.point.set(before.point);
        self.previous.set(before.previous);
        self.current.set(before.current);
        self.events.borrow_mut().truncate(before.events);
        *self.open.borrow_mut() = before.open;
        self.skip_marks();
    }

    async fn run(&self, construct: Construct, interrupt: bool, keep: bool) -> bool {
        self.peek().await;
        let before = self.store();
        if !construct.is_partial() {
            self.current.set(Some(construct));
        }
        let found = construct.is_enabled(self.shared.extensions)
            && Box::pin(construct.read(self, interrupt)).await
            // What follows may depend on the next line.
            && {
                self.peek().await;
                true
            };
        if found && keep {
            let mut resolvers = self.resolvers.borrow_mut();
            if let Some(resolver) = construct.resolver()
                && !resolvers.contains(&resolver)
            {
                resolvers.push(resolver);
            }
            construct.complete(self, before.events);
        } else {
            self.restore(before);
        }
        found
    }

    /// Reads a construct if it is there.
    pub async fn attempt(&self, construct: Construct) -> bool {
        self.run(construct, self.interrupt.get(), true).await
    }

    /// Whether a construct is there, without reading it.
    pub async fn check(&self, construct: Construct) -> bool {
        self.run(construct, self.interrupt.get(), false).await
    }

    /// Reads the first construct that fits.
    pub async fn attempt_any(&self, field: Field) -> bool {
        for &construct in field.constructs(self.peek().await) {
            if self.attempt(construct).await {
                return true;
            }
        }
        false
    }

    /// Whether a paragraph would end here.
    pub async fn is_interrupted(&self) -> bool {
        for &construct in Field::Flow.constructs(self.peek().await) {
            if self.run(construct, true, false).await {
                return true;
            }
        }
        false
    }
}
