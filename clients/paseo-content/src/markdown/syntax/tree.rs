//! The parts of a text as a tree, with where each one is in the source.

use std::ops::Range;

use super::{
    definition::normalize,
    references::{named, numbered},
    token::{Event, Kind as Part, Point, Token, TokenId},
    tokenizer::Shared,
};

/// Where a link goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub url: String,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Root,
    Paragraph,
    Heading(u8),
    ThematicBreak,
    Quote,
    List {
        start: Option<u32>,
    },
    ListItem,
    Code(String),
    Html(String),
    Definition {
        label: String,
        target: Target,
    },
    Table,
    TableRow,
    TableCell,

    Text(String),
    Emphasis,
    Strong,
    InlineCode(String),
    Break,
    Link(Target),
    Image {
        alt: String,
        target: Target,
    },
    /// A link to the target of a definition.
    LinkReference {
        label: String,
    },
    ImageReference {
        alt: String,
        label: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeId(usize);

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    /// Where it is, in bytes.
    pub range: Range<usize>,
    /// The line where it starts, from 1.
    pub first_line: usize,
    pub last_line: usize,
    pub children: Vec<NodeId>,
}

/// What a text consists of.
#[derive(Clone, Debug)]
pub struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    pub const ROOT: NodeId = NodeId(0);

    pub fn get(&self, node: NodeId) -> &Node {
        &self.nodes[node.0]
    }

    pub fn children(&self, node: NodeId) -> impl DoubleEndedIterator<Item = &Node> {
        self.get(node).children.iter().map(|&child| self.get(child))
    }

    /// The blocks that the text consists of.
    pub fn blocks(&self) -> impl DoubleEndedIterator<Item = &Node> {
        self.children(Self::ROOT)
    }

    /// A node and all in it, in the order of the source.
    pub fn walk(&self, from: NodeId) -> impl Iterator<Item = NodeId> {
        let mut next = vec![from];
        std::iter::from_fn(move || {
            let node = next.pop()?;
            next.extend(self.get(node).children.iter().rev());
            Some(node)
        })
    }
}

/// Puts items into lists, which the tokenizers do not do. Gives where the list ends now.
fn add_items(events: &mut Vec<Event>, start: usize, end: usize, shared: &Shared) -> usize {
    let mut depth = 0;
    let mut item: Option<TokenId> = None;
    let mut changed: Vec<Event> = Vec::with_capacity(end - start);
    for &event in &events[start..=end] {
        let kind = shared.kind(event);
        if matches!(
            kind,
            Part::ListOrdered | Part::ListUnordered | Part::BlockQuote
        ) {
            depth += if event.enter { 1 } else { -1 };
        }
        let is_item = depth == 1 && event.enter && kind == Part::ListItemPrefix;
        let is_end = depth == 0 && !event.enter;
        if is_item || is_end {
            if let Some(item) = item {
                let line = first_blank_line(&changed, shared);
                let end = match line {
                    Some(line) => shared.start(changed[line].token),
                    None => shared.end(event.token),
                };
                shared.set(item, |token| token.end = end);
                let exit = Event {
                    enter: false,
                    token: item,
                    stream: event.stream,
                };
                changed.insert(line.unwrap_or(changed.len()), exit);
            }
            if is_item {
                let start = shared.start(event.token);
                let token = shared.add(Token::new(Part::ListItem, start, start));
                item = Some(token);
                changed.push(Event {
                    enter: true,
                    token,
                    stream: event.stream,
                });
            }
        }
        changed.push(event);
    }
    let new_end = start + changed.len() - 1;
    events.splice(start..=end, changed);
    new_end
}

/// The first of the line endings after an item, if there are some.
fn first_blank_line(events: &[Event], shared: &Shared) -> Option<usize> {
    let mut line: Option<usize> = None;
    for (index, &event) in events.iter().enumerate().rev() {
        match shared.kind(event) {
            Part::LineEnding | Part::LineEndingBlank => {
                if event.enter {
                    if let Some(line) = line {
                        shared.set(events[line].token, |token| {
                            token.kind = Part::LineEndingBlank
                        });
                    }
                    shared.set(event.token, |token| token.kind = Part::LineEnding);
                    line = Some(index);
                }
            }
            Part::LinePrefix
            | Part::BlockQuotePrefix
            | Part::BlockQuotePrefixWhitespace
            | Part::BlockQuoteMarker
            | Part::ListItemIndent => {}
            _ => break,
        }
    }
    line
}

/// Something that is being put together.
enum Open {
    Node(NodeId),
    /// Text that becomes a property of a node, not one of its children.
    Aside(Vec<NodeId>),
}

struct Builder<'a> {
    shared: &'a Shared,
    nodes: Vec<Node>,
    open: Vec<Open>,
    /// The label of the link or image that is being read.
    label: String,
    expects_number: bool,
    /// A hard break was read, and the end of its line follows.
    after_break: bool,
    in_code: bool,
    in_reference: bool,
    in_setext_heading: bool,
    in_table: bool,
    /// The base of a character's number.
    base: Option<u32>,
}

/// Builds the tree from the events of a whole text.
pub fn build(mut events: Vec<Event>, shared: &Shared) -> Tree {
    let mut lists = Vec::new();
    let mut index = 0;
    while index < events.len() {
        if matches!(
            shared.kind(events[index]),
            Part::ListOrdered | Part::ListUnordered
        ) {
            if events[index].enter {
                lists.push(index);
            } else {
                let start = lists.pop().expect("the list was entered");
                index = add_items(&mut events, start, index, shared);
            }
        }
        index += 1;
    }
    let first = Point {
        line: 1,
        column: 1,
        ..Point::default()
    };
    let start = events
        .first()
        .map_or(first, |event| shared.start(event.token));
    let end = events
        .len()
        .checked_sub(2)
        .map_or(first, |index| shared.end(events[index].token));
    let root = Node {
        kind: Kind::Root,
        range: start.offset..end.offset,
        first_line: start.line,
        last_line: end.line,
        children: Vec::new(),
    };
    let mut builder = Builder {
        shared,
        nodes: vec![root],
        open: vec![Open::Node(Tree::ROOT)],
        label: String::new(),
        expects_number: false,
        after_break: false,
        in_code: false,
        in_reference: false,
        in_setext_heading: false,
        in_table: false,
        base: None,
    };
    for event in events {
        if event.enter {
            builder.enter(event);
        } else {
            builder.exit(event);
        }
    }
    Tree {
        nodes: builder.nodes,
    }
}

impl Builder<'_> {
    fn enter(&mut self, event: Event) {
        let kind = match self.shared.kind(event) {
            Part::BlockQuote => Kind::Quote,
            Part::ListOrdered => {
                self.expects_number = true;
                Kind::List { start: None }
            }
            Part::ListUnordered => Kind::List { start: None },
            Part::ListItem => Kind::ListItem,
            Part::AtxHeading | Part::SetextHeading => Kind::Heading(0),
            Part::CodeFenced | Part::CodeIndented => Kind::Code(String::new()),
            Part::Definition => Kind::Definition {
                label: String::new(),
                target: Target::default(),
            },
            Part::HtmlFlow | Part::HtmlText => Kind::Html(String::new()),
            Part::Paragraph => Kind::Paragraph,
            Part::ThematicBreak => Kind::ThematicBreak,
            Part::Table => {
                self.in_table = true;
                Kind::Table
            }
            Part::TableRow => Kind::TableRow,
            Part::TableCell => Kind::TableCell,
            Part::Autolink | Part::Link => Kind::Link(Target::default()),
            Part::CodeText => Kind::InlineCode(String::new()),
            Part::Emphasis => Kind::Emphasis,
            Part::Strong => Kind::Strong,
            Part::HardBreakEscape | Part::HardBreakTrailing => Kind::Break,
            Part::Image => Kind::Image {
                alt: String::new(),
                target: Target::default(),
            },

            Part::AutolinkEmail
            | Part::AutolinkProtocol
            | Part::CharacterEscape
            | Part::CharacterReference
            | Part::CodeFlowValue
            | Part::CodeTextData
            | Part::Data
            | Part::HtmlFlowData
            | Part::HtmlTextData => return self.enter_text(event.token),
            Part::CodeFencedFenceInfo
            | Part::CodeFencedFenceMeta
            | Part::DefinitionDestinationString
            | Part::DefinitionLabelString
            | Part::DefinitionTitleString
            | Part::Label
            | Part::ReferenceString
            | Part::ResourceDestinationString
            | Part::ResourceTitleString => return self.open.push(Open::Aside(Vec::new())),
            _ => return,
        };
        let has_text = matches!(kind, Kind::Html(_) | Kind::InlineCode(_))
            || self.shared.kind(event) == Part::CodeIndented;
        let node = self.add(kind, event.token);
        self.open.push(Open::Node(node));
        if has_text {
            self.open.push(Open::Aside(Vec::new()));
        }
    }

    fn exit(&mut self, event: Event) {
        match self.shared.kind(event) {
            Part::BlockQuote
            | Part::ListOrdered
            | Part::ListUnordered
            | Part::ListItem
            | Part::AtxHeading
            | Part::Autolink
            | Part::CharacterReference
            | Part::Definition
            | Part::Emphasis
            | Part::Paragraph
            | Part::Strong
            | Part::TableCell
            | Part::TableRow
            | Part::ThematicBreak => self.leave(event.token),
            Part::ListItemValue => {
                if std::mem::take(&mut self.expects_number)
                    && let Some(&Open::Node(list)) = self.open.iter().rev().nth(1)
                {
                    self.nodes[list.0].kind = Kind::List {
                        start: self.shared.text(event).parse().ok(),
                    };
                }
            }
            Part::AtxHeadingSequence => {
                let size = self.shared.text(event).len();
                if let Kind::Heading(level @ 0) = self.top() {
                    *level = size as u8;
                }
            }
            Part::SetextHeadingText => self.in_setext_heading = true,
            Part::SetextHeadingLineSequence => {
                *self.top() = Kind::Heading(if self.shared.text(event).starts_with('=') {
                    1
                } else {
                    2
                });
            }
            Part::SetextHeading => {
                self.in_setext_heading = false;
                self.leave(event.token);
            }
            Part::Table => {
                self.in_table = false;
                self.leave(event.token);
            }

            Part::CodeFencedFence => {
                if !std::mem::replace(&mut self.in_code, true) {
                    self.open.push(Open::Aside(Vec::new()));
                }
            }
            Part::CodeFencedFenceInfo | Part::CodeFencedFenceMeta => {
                self.open.pop();
            }
            Part::CodeFenced => {
                self.in_code = false;
                let text = self.close_aside();
                let text = without_line_ending(&text);
                let start = text
                    .strip_prefix("\r\n")
                    .or_else(|| text.strip_prefix(['\r', '\n']));
                *self.top() = Kind::Code(start.unwrap_or(text).to_owned());
                self.leave(event.token);
            }
            Part::CodeIndented => {
                let text = self.close_aside();
                *self.top() = Kind::Code(without_line_ending(&text).to_owned());
                self.leave(event.token);
            }
            Part::CodeText => {
                let text = self.close_aside();
                *self.top() = Kind::InlineCode(if self.in_table {
                    without_escaped_pipes(&text)
                } else {
                    text
                });
                self.leave(event.token);
            }
            Part::HtmlFlow | Part::HtmlText => {
                let text = self.close_aside();
                *self.top() = Kind::Html(text);
                self.leave(event.token);
            }

            Part::CharacterEscapeValue
            | Part::CodeFlowValue
            | Part::CodeTextData
            | Part::Data
            | Part::HtmlFlowData
            | Part::HtmlTextData => self.leave_text(event),
            Part::AutolinkEmail | Part::AutolinkProtocol => {
                self.leave_text(event);
                let is_email = self.shared.kind(event) == Part::AutolinkEmail;
                let address = self.shared.text(event);
                self.target().url = if is_email {
                    format!("mailto:{address}")
                } else {
                    address
                };
            }
            Part::CharacterReferenceMarkerNumeric => self.base = Some(10),
            Part::CharacterReferenceMarkerHexadecimal => self.base = Some(16),
            Part::CharacterReferenceValue => {
                let name = self.shared.text(event);
                let value = match self.base.take() {
                    Some(base) => numbered(&name, base).to_string(),
                    None => named(&name).unwrap_or_default().to_owned(),
                };
                self.append(&value);
            }
            Part::HardBreakEscape | Part::HardBreakTrailing => {
                self.after_break = true;
                self.leave(event.token);
            }
            Part::LineEnding => self.line_ending(event),

            Part::DefinitionLabelString => {
                self.open.pop();
                let text = self.label_of(event);
                if let Kind::Definition { label, .. } = self.top() {
                    *label = text;
                }
            }
            Part::DefinitionDestinationString | Part::ResourceDestinationString => {
                self.target_text(|target, text| target.url = text);
            }
            Part::DefinitionTitleString | Part::ResourceTitleString => {
                self.target_text(|target, text| target.title = Some(text));
            }
            Part::LabelText => self.label = self.label_of(event),
            Part::Label => {
                self.in_reference = true;
                let Some(Open::Aside(children)) = self.open.pop() else {
                    unreachable!("the label was entered")
                };
                let text = self.text(&children);
                match self.top() {
                    Kind::Image { alt, .. } => *alt = text,
                    _ => *self.children() = children,
                }
            }
            Part::ReferenceString => {
                self.open.pop();
                self.label = self.label_of(event);
            }
            Part::Resource => self.in_reference = false,
            Part::Link | Part::Image => {
                if self.in_reference {
                    let label = std::mem::take(&mut self.label);
                    let kind = self.top();
                    *kind = match kind {
                        Kind::Image { alt, .. } => Kind::ImageReference {
                            alt: std::mem::take(alt),
                            label,
                        },
                        _ => Kind::LinkReference { label },
                    };
                }
                self.leave(event.token);
            }
            _ => {}
        }
    }

    /// Adds a node to what is open.
    fn add(&mut self, kind: Kind, token: TokenId) -> NodeId {
        let node = NodeId(self.nodes.len());
        let start = self.shared.start(token);
        self.nodes.push(Node {
            kind,
            range: start.offset..start.offset,
            first_line: start.line,
            last_line: start.line,
            children: Vec::new(),
        });
        self.children().push(node);
        node
    }

    fn children(&mut self) -> &mut Vec<NodeId> {
        match self.open.last_mut().expect("the root is open") {
            Open::Node(node) => &mut self.nodes[node.0].children,
            Open::Aside(children) => children,
        }
    }

    /// The node that is open.
    fn top(&mut self) -> &mut Kind {
        match self.open.last() {
            Some(Open::Node(node)) => &mut self.nodes[node.0].kind,
            _ => unreachable!("a node is open"),
        }
    }

    fn end(&mut self, node: NodeId, token: TokenId) {
        let end = self.shared.end(token);
        self.nodes[node.0].range.end = end.offset;
        self.nodes[node.0].last_line = end.line;
    }

    fn leave(&mut self, token: TokenId) {
        if let Some(Open::Node(node)) = self.open.pop() {
            self.end(node, token);
        }
    }

    /// Goes on with the text before, or starts one.
    fn enter_text(&mut self, token: TokenId) {
        let last = self.children().last().copied();
        let node = match last {
            Some(node) if matches!(self.nodes[node.0].kind, Kind::Text(_)) => node,
            _ => self.add(Kind::Text(String::new()), token),
        };
        self.open.push(Open::Node(node));
    }

    fn append(&mut self, more: &str) {
        if let Kind::Text(text) = self.top() {
            text.push_str(more);
        }
    }

    fn leave_text(&mut self, event: Event) {
        let text = self.shared.text(event);
        self.append(&text);
        self.leave(event.token);
    }

    fn line_ending(&mut self, event: Event) {
        if std::mem::take(&mut self.after_break) {
            if let Some(&line_break) = self.children().last() {
                self.end(line_break, event.token);
            }
            return;
        }
        let keeps = match self.open.last() {
            Some(Open::Node(node)) => {
                matches!(
                    self.nodes[node.0].kind,
                    Kind::Emphasis | Kind::Heading(_) | Kind::Paragraph | Kind::Strong
                )
            }
            _ => true,
        };
        if keeps && !self.in_setext_heading {
            self.enter_text(event.token);
            self.leave_text(event);
        }
    }

    fn close_aside(&mut self) -> String {
        match self.open.pop() {
            Some(Open::Aside(children)) => self.text(&children),
            _ => unreachable!("an aside is open"),
        }
    }

    /// The text of nodes, without their form.
    fn text(&self, nodes: &[NodeId]) -> String {
        let mut text = String::new();
        let mut next: Vec<NodeId> = nodes.iter().rev().copied().collect();
        while let Some(node) = next.pop() {
            let node = &self.nodes[node.0];
            match &node.kind {
                Kind::Text(value)
                | Kind::InlineCode(value)
                | Kind::Code(value)
                | Kind::Html(value) => {
                    text.push_str(value);
                }
                Kind::Image { alt, .. } | Kind::ImageReference { alt, .. } => text.push_str(alt),
                _ => next.extend(node.children.iter().rev()),
            }
        }
        text
    }

    fn label_of(&self, event: Event) -> String {
        normalize(&self.shared.text(event)).to_lowercase()
    }

    fn target(&mut self) -> &mut Target {
        match self.top() {
            Kind::Definition { target, .. } | Kind::Image { target, .. } | Kind::Link(target) => {
                target
            }
            _ => unreachable!("only links, images and definitions have a target"),
        }
    }

    fn target_text(&mut self, set: impl FnOnce(&mut Target, String)) {
        let text = self.close_aside();
        set(self.target(), text);
    }
}

fn without_line_ending(text: &str) -> &str {
    text.strip_suffix("\r\n")
        .or_else(|| text.strip_suffix(['\r', '\n']))
        .unwrap_or(text)
}

fn without_escaped_pipes(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        match rest.next_if(|&next| c == '\\' && matches!(next, '\\' | '|')) {
            Some('|') => result.push('|'),
            Some(next) => result.extend([c, next]),
            None => result.push(c),
        }
    }
    result
}
