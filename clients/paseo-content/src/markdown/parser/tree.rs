//! What a markdown source says, as a tree.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    pub children: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Document,
    /// `tight` stands for the text of a list item without blank lines around it.
    Paragraph {
        tight: bool,
    },
    /// From 1 to 6.
    Heading {
        level: u8,
    },
    Quote,
    Admonition(Admonition),
    Bullets,
    Numbers {
        start: u32,
    },
    Item {
        task: Option<Task>,
    },
    Code {
        language: Option<String>,
        fenced: bool,
    },
    Rule,
    Table {
        columns: usize,
    },
    TableHead,
    TableBody,
    Row,
    Cell {
        header: bool,
        align: Align,
    },
    Video {
        url: String,
    },
    DisplayMath,

    Text(String),
    HardBreak,
    SoftBreak,
    Strong,
    Emphasis,
    Strikethrough,
    Spoiler,
    InlineCode,
    InlineMath,
    Link(Target),
    /// Text or code that nobody wrote as a link, but that is an address or names a file.
    FoundLink(String),
    Image(Target),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub url: String,
    pub title: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Open,
    Done,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Unset,
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admonition {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Admonition {
    pub const ALL: [Self; 5] = [
        Self::Note,
        Self::Tip,
        Self::Important,
        Self::Warning,
        Self::Caution,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Tip => "Tip",
            Self::Important => "Important",
            Self::Warning => "Warning",
            Self::Caution => "Caution",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Tip => "tip",
            Self::Important => "important",
            Self::Warning => "warning",
            Self::Caution => "caution",
        }
    }
}

impl Kind {
    pub fn is_block(&self) -> bool {
        !matches!(
            self,
            Self::Text(_)
                | Self::HardBreak
                | Self::SoftBreak
                | Self::Strong
                | Self::Emphasis
                | Self::Strikethrough
                | Self::Spoiler
                | Self::InlineCode
                | Self::InlineMath
                | Self::Link(_)
                | Self::FoundLink(_)
                | Self::Image(_)
        )
    }
}

impl Kind {
    /// Whether it can be in another one of its kind.
    fn can_nest(&self) -> bool {
        matches!(
            self,
            Self::Quote
                | Self::Admonition(_)
                | Self::Bullets
                | Self::Numbers { .. }
                | Self::Strong
                | Self::Emphasis
                | Self::Strikethrough
                | Self::Spoiler
                | Self::Link(_)
                | Self::Image(_)
        )
    }
}

impl Node {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            children: Vec::new(),
        }
    }

    /// All text below this node, in order.
    pub fn text(&self) -> String {
        fn collect(node: &Node, into: &mut String) {
            match &node.kind {
                Kind::Text(text) => into.push_str(text),
                Kind::HardBreak | Kind::SoftBreak => into.push('\n'),
                _ => node.children.iter().for_each(|child| collect(child, into)),
            }
        }
        let mut text = String::new();
        collect(self, &mut text);
        text
    }

    /// Whether a selection can start or end in this node itself. The leaves are counted in the order of the text, and
    /// an admonition is one for its title.
    pub fn is_leaf(&self) -> bool {
        matches!(
            self.kind,
            Kind::Text(_)
                | Kind::HardBreak
                | Kind::SoftBreak
                | Kind::Image(_)
                | Kind::InlineMath
                | Kind::DisplayMath
                | Kind::Video { .. }
                | Kind::Rule
                | Kind::Admonition(_)
        )
    }

    /// The children that leaves can be in. Pictures and formulas are leaves as a whole.
    pub fn holding_leaves(&self) -> &[Self] {
        match self.kind {
            Kind::Image(_) | Kind::InlineMath | Kind::DisplayMath => &[],
            _ => &self.children,
        }
    }

    /// One of the leaves in and below this node.
    pub fn leaf(&self, number: usize) -> Option<&Self> {
        fn find<'n>(node: &'n Node, left: &mut usize) -> Option<&'n Node> {
            if node.is_leaf() {
                if *left == 0 {
                    return Some(node);
                }
                *left -= 1;
            }
            node.holding_leaves()
                .iter()
                .find_map(|child| find(child, left))
        }
        find(self, &mut { number })
    }

    fn is_separator(&self) -> bool {
        match &self.kind {
            Kind::HardBreak | Kind::SoftBreak => true,
            Kind::Text(text) => text
                .bytes()
                .all(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r')),
            _ => false,
        }
    }
}

/// Quotes, lists and emphasis that are nested deeper than this are left out, but not what is in them. The original has
/// no limit, but it does not draw such text on the program's stack.
pub const MAX_DEPTH: usize = 200;

/// Builds the tree from what the parser finds, in order.
pub struct Builder {
    /// The open nodes, the document first.
    open: Vec<Node>,
    /// For each node that was entered, whether it is in the tree.
    entered: Vec<bool>,
    text: Vec<u8>,
    in_cell: bool,
}

impl Builder {
    pub fn new() -> Self {
        Self {
            open: vec![Node::new(Kind::Document)],
            entered: Vec::new(),
            text: Vec::new(),
            in_cell: false,
        }
    }

    fn last(&mut self) -> &mut Node {
        self.open.last_mut().expect("the document stays open")
    }

    fn add(&mut self, node: Node) {
        self.last().children.push(node);
    }

    fn flush(&mut self) {
        if !self.text.is_empty() {
            let text = super::text::string(&std::mem::take(&mut self.text));
            self.add(Node::new(Kind::Text(text)));
        }
    }

    pub fn enter(&mut self, kind: Kind) {
        self.flush();
        let is_in_list = matches!(self.last().kind, Kind::Bullets | Kind::Numbers { .. });
        let is_kept = match kind {
            Kind::Item { .. } => is_in_list,
            _ => self.open.len() <= MAX_DEPTH || !kind.can_nest(),
        };
        self.entered.push(is_kept);
        if is_kept {
            self.in_cell |= matches!(kind, Kind::Cell { .. });
            self.open.push(Node::new(kind));
        }
    }

    pub fn leave(&mut self) {
        self.flush();
        if self.entered.pop() == Some(true) {
            let node = self.open.pop().expect("an entered node is open");
            self.in_cell &= !matches!(node.kind, Kind::Cell { .. });
            self.add(node);
        }
    }

    /// Adds a node that holds nothing.
    pub fn leaf(&mut self, kind: Kind) {
        self.flush();
        self.add(Node::new(kind));
    }

    /// Adds a video. Paseo puts it before any text of a list item that comes right before it.
    pub fn video(&mut self, url: String) {
        self.add(Node::new(Kind::Video { url }));
    }

    pub fn verbatim(&mut self, text: &[u8]) {
        self.text.extend(text);
    }

    /// Adds words. A table cell can't have lines, so there U+2028 stands for a new line.
    pub fn words(&mut self, mut text: &[u8]) {
        const LINE_SEPARATOR: &[u8] = "\u{2028}".as_bytes();
        while self.in_cell
            && let Some(at) = text
                .windows(LINE_SEPARATOR.len())
                .position(|part| part == LINE_SEPARATOR)
        {
            self.text.extend(&text[..at]);
            if self.text.last() == Some(&b' ') {
                self.text.pop();
            }
            self.leaf(Kind::HardBreak);
            text = &text[at + LINE_SEPARATOR.len()..];
            text = text.strip_prefix(b" ").unwrap_or(text);
        }
        self.text.extend(text);
    }

    pub fn finish(mut self) -> Node {
        while !self.entered.is_empty() {
            self.leave();
        }
        self.flush();
        let mut document = self.open.pop().expect("the document stays open");
        lift_display_math(&mut document);
        wrap_item_text(&mut document);
        lift_videos(&mut document);
        document
    }
}

/// Display math next to a line break or an end of its paragraph becomes a block of its own.
fn lift_display_math(document: &mut Node) {
    let mut blocks = Vec::with_capacity(document.children.len());
    for block in std::mem::take(&mut document.children) {
        let children = &block.children;
        let stands_alone = |at: usize| {
            children[at].kind == Kind::DisplayMath
                && (at == 0
                    || children[at - 1].is_separator()
                    || children.get(at + 1).is_none_or(Node::is_separator))
        };
        let alone: Vec<bool> = (0..children.len()).map(stands_alone).collect();
        if !matches!(block.kind, Kind::Paragraph { .. }) || !alone.contains(&true) {
            blocks.push(block);
            continue;
        }
        let mut run = Vec::new();
        for (child, alone) in block.children.into_iter().zip(alone) {
            if alone {
                blocks.extend(trimmed_paragraph(std::mem::take(&mut run)));
                blocks.push(child);
            } else {
                run.push(child);
            }
        }
        blocks.extend(trimmed_paragraph(run));
    }
    document.children = blocks;
}

fn trimmed_paragraph(mut run: Vec<Node>) -> Option<Node> {
    while run.last().is_some_and(Node::is_separator) {
        run.pop();
    }
    let start = run.iter().position(|node| !node.is_separator())?;
    Some(Node {
        kind: Kind::Paragraph { tight: false },
        children: run.split_off(start),
    })
}

/// Puts the bare text of list items into paragraphs, so that an item holds only blocks.
fn wrap_item_text(node: &mut Node) {
    node.children.iter_mut().for_each(wrap_item_text);
    if !matches!(node.kind, Kind::Item { .. }) {
        return;
    }
    let mut blocks: Vec<Node> = Vec::with_capacity(node.children.len());
    let mut run = Vec::new();
    let end_run = |run: &mut Vec<Node>, blocks: &mut Vec<Node>| {
        let run = std::mem::take(run);
        if run.iter().all(Node::is_separator) {
            blocks.extend(run);
        } else {
            blocks.push(Node {
                kind: Kind::Paragraph { tight: true },
                children: run,
            });
        }
    };
    for child in std::mem::take(&mut node.children) {
        if child.kind.is_block() {
            end_run(&mut run, &mut blocks);
            blocks.push(child);
        } else {
            run.push(child);
        }
    }
    end_run(&mut run, &mut blocks);
    node.children = blocks;
}

/// A list item with only a video in it becomes the video, and splits its list.
fn lift_videos(node: &mut Node) {
    let is_video = |item: &Node| {
        matches!(item.kind, Kind::Item { .. })
            && matches!(
                item.children.as_slice(),
                [Node {
                    kind: Kind::Video { .. },
                    ..
                }]
            )
    };
    let mut blocks = Vec::with_capacity(node.children.len());
    for mut block in std::mem::take(&mut node.children) {
        if matches!(block.kind, Kind::Quote | Kind::Admonition(_)) {
            lift_videos(&mut block);
        }
        let kind = match block.kind {
            Kind::Bullets => Kind::Bullets,
            Kind::Numbers { .. } => Kind::Numbers { start: 1 },
            _ => {
                blocks.push(block);
                continue;
            }
        };
        if !block.children.iter().any(is_video) {
            blocks.push(block);
            continue;
        }
        let mut items = Vec::new();
        for item in block.children {
            if is_video(&item) {
                if !items.is_empty() {
                    blocks.push(Node {
                        kind: kind.clone(),
                        children: std::mem::take(&mut items),
                    });
                }
                blocks.extend(item.children);
            } else {
                items.push(item);
            }
        }
        if !items.is_empty() {
            blocks.push(Node {
                kind,
                children: items,
            });
        }
    }
    node.children = blocks;
}
