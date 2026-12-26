//! What Markdown consists of when it is shown: blocks in blocks, with shaped text in them.
//!
//! None of this depends on the width that there is.

use std::rc::Rc;

use gpui::{Hsla, SharedString};
use paseo_content::diagrams::is_diagram;
use paseo_content::links::Written;
use paseo_content::markdown::copy::Spot;
use paseo_content::markdown::{Admonition, Align, Kind, Node, Target, Task};

use super::code::colored;
use super::diagram::Frame;
use super::face::{Face, FaceKind, Fonts};
use super::formula::{Piece, formula};
use super::passage::{
    Builder, Frame as LetterFrame, Look, Margin, Object, ObjectKind, Passage, Setting, Side,
    Spaces, Stands,
};
use super::picture::{Picture, Pictures};
use super::style::{
    CHECKBOX, CODE_PADDING, CODE_RADIUS, FORMULA_PADDING, GLYPH_INSET, ITEM_GAP, LIST_INDENT,
    QUOTE_EDGE, QUOTE_INDENT, QUOTE_PADDING, Style,
};

/// Distances from the edges of a box.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct Block {
    pub above: f32,
    pub below: f32,
    pub content: Content,
}

#[derive(Debug, Clone)]
pub(crate) enum Content {
    Text(Box<Text>),
    Group(Box<Group>),
    Rule(Hsla),
    Table(Box<Table>),
    /// A picture of its own. The number says which one it is of the document.
    Picture(usize),
    Diagram(Box<Diagram>),
    Formula(Box<Equation>),
    Video,
}

/// The picture of a diagram, in the place of its source.
#[derive(Debug, Clone)]
pub(crate) struct Diagram {
    /// Which one it is of the document.
    pub number: usize,
    pub frame: Frame,
    pub surface: Hsla,
    /// Where its source starts and ends.
    pub whole: (Spot, Spot),
}

/// A formula of its own.
#[derive(Debug, Clone)]
pub(crate) struct Equation {
    pub rows: Vec<Vec<Rc<Piece>>>,
    /// Stands at the right.
    pub tag: Vec<Rc<Piece>>,
    pub color: Hsla,
    pub origin: Spot,
}

/// A part of a formula in a text.
#[derive(Debug, Clone)]
pub(crate) struct InText {
    pub piece: Rc<Piece>,
    pub color: Hsla,
    pub origin: Spot,
}

#[derive(Debug, Clone)]
pub(crate) struct Text {
    pub passage: Rc<Passage>,
    pub setting: Setting,
}

/// Blocks below each other, perhaps in a box of their own.
#[derive(Debug, Clone, Default)]
pub(crate) struct Group {
    pub children: Vec<Block>,
    pub padding: Edges,
    pub surface: Option<Hsla>,
    pub radius: f32,
    /// A line at the left side, and how wide it is.
    pub edge: Option<(Hsla, f32)>,
    pub marker: Option<Marker>,
    pub icon: Option<(Admonition, f32, Hsla)>,
    pub copies: Option<Copies>,
    /// Which diagram of the document it is the source of.
    pub diagram: Option<usize>,
}

/// What the button in the corner of a block copies.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Copies {
    Code(SharedString),
    /// Everything in a quote. The number says which one it is of the document.
    Quote(usize),
}

/// What stands before an item of a list, at the height of its first line.
#[derive(Debug, Clone)]
pub(crate) enum Marker {
    Bullet {
        shape: Bullet,
        face: Face,
        color: Hsla,
    },
    Number(Rc<Passage>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bullet {
    Disc,
    Circle,
    Square,
}

#[derive(Debug, Clone)]
pub(crate) struct Table {
    pub columns: usize,
    pub rows: Vec<Row>,
    pub border: Hsla,
}

#[derive(Debug, Clone)]
pub(crate) struct Row {
    pub surface: Hsla,
    /// What is in each: text, and perhaps pictures between.
    pub cells: Vec<Vec<Block>>,
}

/// A place to go to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Link {
    pub target: Target,
    /// Whether nobody wrote it as a link.
    pub is_found: bool,
    pub is_code: bool,
    /// What it says, if it is only text.
    pub text: Option<String>,
}

impl Link {
    pub fn written(&self) -> Written<'_> {
        Written {
            url: &self.target.url,
            title: self.target.title.as_deref(),
            text: self.text.as_deref(),
        }
    }

    pub fn is_inert(&self) -> bool {
        self.written().is_inert()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Figure {
    /// Where it is, as somebody wrote it.
    pub source: String,
    pub description: String,
    pub link: Option<usize>,
    pub origin: Spot,
    /// How wide it is if it is one high.
    pub aspect: f32,
}

/// A whole document.
#[derive(Debug, Clone, Default)]
pub(crate) struct Blocks {
    pub blocks: Vec<Block>,
    pub links: Vec<Link>,
    pub figures: Vec<Figure>,
    pub formulas: Vec<InText>,
}

/// Where a node is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Parent {
    Document,
    Quote,
    Item,
}

#[derive(Clone, Copy)]
struct Inside {
    parent: Parent,
    /// Whether it ends the document. Then there is no space after it.
    is_last: bool,
    /// How many lists it is in.
    lists: usize,
}

struct Reader<'a> {
    style: &'a Style,
    fonts: &'a Fonts<'a>,
    pictures: &'a Pictures,
    found: Blocks,
    /// The next leaf of the tree. See [`Node::is_leaf`].
    leaf: usize,
    quotes: usize,
    /// The pictures of diagrams that people see now.
    frames: &'a [Option<Frame>],
    next_diagram: usize,
    /// The blocks that ended the text before them, as formulas of their own do.
    breaks: Vec<Break>,
    /// Whether pictures end it too.
    pictures_break: bool,
}

/// A block in the middle of a text.
struct Break {
    before: Builder,
    content: Content,
}

/// What is there to show in the place of what somebody wrote.
#[derive(Clone, Copy)]
pub(crate) struct Media<'a> {
    pub pictures: &'a Pictures,
    /// For each diagram, `None` if people see its source.
    pub frames: &'a [Option<Frame>],
}

pub(crate) fn read(document: &Node, style: &Style, fonts: &Fonts, media: Media) -> Blocks {
    let mut reader = Reader {
        style,
        fonts,
        pictures: media.pictures,
        frames: media.frames,
        next_diagram: 0,
        found: Blocks::default(),
        leaf: 0,
        quotes: 0,
        breaks: Vec::new(),
        pictures_break: false,
    };
    let count = document.children.len();
    let mut blocks = Vec::with_capacity(count);
    for (at, node) in document.children.iter().enumerate() {
        let inside = Inside {
            parent: Parent::Document,
            is_last: at + 1 == count,
            lists: 0,
        };
        blocks.extend(reader.block(node, inside));
    }
    Blocks {
        blocks,
        ..reader.found
    }
}

impl Reader<'_> {
    fn origin(&mut self) -> Spot {
        self.leaf += 1;
        Spot {
            leaf: self.leaf - 1,
            at: 0,
        }
    }

    fn below(&self, inside: Inside) -> f32 {
        if inside.is_last { 0. } else { self.style.gap }
    }

    fn block(&mut self, node: &Node, inside: Inside) -> Vec<Block> {
        let below = self.below(inside);
        let content = match &node.kind {
            Kind::Paragraph { .. } => return self.paragraph(node, inside),
            Kind::Heading { level } => self.heading(node, *level, inside),
            Kind::Quote => Content::Group(Box::new(self.quote(node, inside))),
            Kind::Admonition(kind) => {
                Content::Group(Box::new(self.admonition(node, *kind, inside)))
            }
            Kind::Bullets | Kind::Numbers { .. } => {
                let is_nested = inside.parent == Parent::Item;
                return vec![Block {
                    above: if is_nested { ITEM_GAP } else { 0. },
                    below: if is_nested { 0. } else { below },
                    content: Content::Group(Box::new(self.list(node, inside))),
                }];
            }
            Kind::Code { language, .. } => {
                let number = is_diagram(&node.kind).then_some(self.next_diagram);
                self.next_diagram += usize::from(number.is_some());
                let frame = number.and_then(|number| *self.frames.get(number)?);
                match number.zip(frame) {
                    Some((number, frame)) => self.diagram(node, number, frame),
                    None => {
                        let mut code = self.code(node, language.as_deref());
                        code.diagram = number;
                        Content::Group(Box::new(code))
                    }
                }
            }
            Kind::Rule => {
                self.origin();
                Content::Rule(self.style.border)
            }
            Kind::Table { columns } => Content::Table(Box::new(self.table(node, *columns, inside))),
            Kind::Video { .. } => {
                self.origin();
                Content::Video
            }
            Kind::DisplayMath => self.formula(node),
            // Text without a paragraph: a line break between the blocks of an item.
            _ => {
                let mut builder = Builder::new(Spaces::Collapse);
                self.inline(node, self.style.look(), &mut builder);
                if builder.is_empty() {
                    return Vec::new();
                }
                return vec![self.text(builder, 0., 0.)];
            }
        };
        vec![Block {
            above: 0.,
            below,
            content,
        }]
    }

    fn setting(&self) -> Setting {
        Setting {
            face: self.style.face(),
            line_height: Some(self.style.line_height()),
            side: Side::Left,
        }
    }

    fn text(&self, builder: Builder, above: f32, below: f32) -> Block {
        let text = Text {
            passage: builder.shape(self.fonts).into(),
            setting: self.setting(),
        };
        Block {
            above,
            below,
            content: Content::Text(Box::new(text)),
        }
    }

    fn paragraph(&mut self, node: &Node, inside: Inside) -> Vec<Block> {
        if node.children.iter().all(is_picture) {
            return self.pictures(node, inside);
        }
        let (above, below) = match inside.parent {
            Parent::Item => (ITEM_GAP, 0.),
            _ => (0., self.below(inside)),
        };
        let mut blocks = self.broken(node, self.style.look(), self.setting(), below, false);
        if let Some(first) = blocks.first_mut() {
            first.above = above;
        }
        if let Some(last) = blocks.last_mut() {
            last.below = last.below.max(below);
        }
        blocks
    }

    /// Pictures that are alone in their paragraph are as wide as they can be.
    fn pictures(&mut self, node: &Node, inside: Inside) -> Vec<Block> {
        let below = self.below(inside);
        let mut pictures = Vec::new();
        let count = node.children.len();
        for (at, mut child) in node.children.iter().enumerate() {
            let below = if at + 1 == count {
                below
            } else {
                self.style.gap
            };
            let mut link = None;
            while let Kind::Link(target) = &child.kind {
                link = Some(self.link(child, target.clone(), false));
                child = &child.children[0];
            }
            if let Kind::Image(target) = &child.kind {
                let figure = self.figure(target, child, link);
                pictures.push(picture_block(figure, below));
            }
        }
        let is_single =
            matches!(node.children.as_slice(), [only] if !matches!(only.kind, Kind::Link(_)));
        if is_single || inside.parent == Parent::Item {
            return pictures;
        }
        vec![Block {
            above: 0.,
            below,
            content: grouped(pictures),
        }]
    }

    /// Text with blocks in it. In headings and tables pictures are blocks too, because the original forgets to put them
    /// in lines there. `below` is the space after such a picture if the text ends with it.
    fn broken(
        &mut self,
        node: &Node,
        look: Look,
        setting: Setting,
        below: f32,
        pictures_break: bool,
    ) -> Vec<Block> {
        let mut builder = Builder::new(Spaces::Collapse);
        self.pictures_break = pictures_break;
        self.children(node, look, &mut builder);
        self.pictures_break = false;
        let breaks = std::mem::take(&mut self.breaks);
        let is_whole = breaks.is_empty();
        let mut blocks = Vec::with_capacity(2 * breaks.len() + 1);
        let text = |builder: Builder, blocks: &mut Vec<Block>| {
            if !builder.is_empty() || is_whole {
                let passage = builder.shape(self.fonts).into();
                blocks.push(Block {
                    above: 0.,
                    below: 0.,
                    content: Content::Text(Box::new(Text { passage, setting })),
                });
            }
        };
        let count = breaks.len();
        for (at, found) in breaks.into_iter().enumerate() {
            text(found.before, &mut blocks);
            let is_last = at + 1 == count && builder.is_empty();
            blocks.push(Block {
                above: 0.,
                below: if is_last && matches!(found.content, Content::Picture(_)) {
                    below
                } else {
                    self.style.gap
                },
                content: found.content,
            });
        }
        text(builder, &mut blocks);
        blocks
    }

    fn heading(&mut self, node: &Node, level: u8, inside: Inside) -> Content {
        let (size, line_height) = self.style.heading(level);
        let face = Face {
            size,
            is_bold: true,
            ..self.style.face()
        };
        let color = if level == 6 {
            self.style.muted
        } else {
            self.style.text
        };
        let look = Look {
            face,
            color,
            ..self.style.look()
        };
        let setting = Setting {
            face,
            line_height: Some(line_height),
            side: Side::Left,
        };
        grouped(self.broken(node, look, setting, self.below(inside), true))
    }

    /// The blocks in a quote or an admonition.
    fn quoted(&mut self, node: &Node, inside: Inside) -> Vec<Block> {
        let count = node.children.len();
        let mut children = Vec::with_capacity(count);
        for (at, child) in node.children.iter().enumerate() {
            let is_last = at + 1 == count;
            let inside = Inside {
                parent: Parent::Quote,
                is_last: inside.is_last && is_last,
                ..inside
            };
            let mut blocks = self.block(child, inside);
            // The space after the last block is left out, but the original forgets quotes.
            if is_last
                && child.kind != Kind::Quote
                && let Some(last) = blocks.last_mut()
            {
                last.below = 0.;
            }
            children.extend(blocks);
        }
        children
    }

    fn quote(&mut self, node: &Node, inside: Inside) -> Group {
        let style = self.style;
        let copies = Copies::Quote(self.quotes);
        self.quotes += 1;
        let children = self.quoted(node, inside);
        let mut padding = quote_padding();
        if style.density.is_narrow {
            padding.top = GLYPH_INSET + style.glyph() + GLYPH_INSET;
        } else {
            padding.right = style.button() + GLYPH_INSET;
        }
        Group {
            children,
            padding,
            surface: Some(style.quote_surface),
            edge: Some((style.quote_edge, QUOTE_EDGE)),
            copies: Some(copies),
            ..Group::default()
        }
    }

    fn admonition(&mut self, node: &Node, kind: Admonition, inside: Inside) -> Group {
        let style = self.style;
        let color = style.admonition(kind);
        let face = Face {
            is_bold: true,
            ..style.face()
        };
        let mut title = Builder::new(Spaces::Collapse);
        let origin = self.origin();
        title.text(
            kind.title(),
            Look {
                face,
                color,
                ..style.look()
            },
            origin,
        );
        let icon = style.size.ceil();
        let title = Group {
            children: vec![Block {
                above: 0.,
                below: 0.,
                content: Content::Text(Box::new(Text {
                    passage: title.shape(self.fonts).into(),
                    setting: Setting {
                        face,
                        line_height: Some(style.size * 1.2),
                        side: Side::Left,
                    },
                })),
            }],
            padding: Edges {
                left: icon + (icon * 0.4).round(),
                ..Edges::default()
            },
            icon: Some((kind, icon, color)),
            ..Group::default()
        };
        let mut children = vec![Block {
            above: 0.,
            below: (style.size * 0.4).round(),
            content: Content::Group(Box::new(title)),
        }];
        children.extend(self.quoted(node, inside));
        Group {
            children,
            padding: quote_padding(),
            surface: Some(style.code_surface),
            edge: Some((color, QUOTE_EDGE)),
            ..Group::default()
        }
    }

    fn list(&mut self, node: &Node, inside: Inside) -> Group {
        let is_task = |item: &Node| matches!(item.kind, Kind::Item { task: Some(_) });
        let is_nested = inside.parent == Parent::Item;
        let is_task_list = !is_nested && node.children.iter().any(is_task);
        let count = node.children.len();
        let mut children = Vec::with_capacity(count);
        for (at, item) in node.children.iter().enumerate() {
            let inside = Inside {
                parent: Parent::Item,
                is_last: inside.is_last && at + 1 == count,
                lists: inside.lists + 1,
            };
            let marker = match node.kind {
                Kind::Numbers { start } => self.number(start as usize + at),
                _ => Marker::Bullet {
                    shape: match inside.lists {
                        1 => Bullet::Disc,
                        2 => Bullet::Circle,
                        _ => Bullet::Square,
                    },
                    face: self.style.face(),
                    color: self.style.text,
                },
            };
            let mut group = self.item(item, inside);
            group.marker = (!is_task(item)).then_some(marker);
            children.push(Block {
                above: if at > 0 { ITEM_GAP } else { 0. },
                below: 0.,
                content: Content::Group(Box::new(group)),
            });
        }
        Group {
            children,
            padding: Edges {
                left: if is_task_list { 0. } else { LIST_INDENT },
                ..Edges::default()
            },
            ..Group::default()
        }
    }

    fn number(&self, number: usize) -> Marker {
        let mut builder = Builder::new(Spaces::Keep { is_colored: false });
        builder.text(&format!("{number}. "), self.style.look(), Spot::default());
        Marker::Number(builder.shape(self.fonts).into())
    }

    /// The first paragraph is next to the marker, and what follows is below it.
    fn item(&mut self, node: &Node, inside: Inside) -> Group {
        let mut look = self.style.look();
        let mut lead = Builder::new(Spaces::Collapse);
        if let Kind::Item { task: Some(task) } = node.kind {
            let is_checked = task == Task::Done;
            let origin = Spot {
                leaf: self.leaf,
                at: 0,
            };
            lead.object(checkbox(is_checked), look, origin);
            if is_checked {
                look.color = self.style.muted;
            }
        }
        let count = node.children.len();
        let inside_at = |at: usize| Inside {
            is_last: inside.is_last && at + 1 == count,
            ..inside
        };
        let mut children = Vec::new();
        let mut rest = node.children.iter().enumerate().peekable();
        if let Some((_, first)) = rest.next_if(|(_, first)| {
            matches!(first.kind, Kind::Paragraph { .. }) && !first.children.iter().all(is_picture)
        }) {
            self.children(first, look, &mut lead);
            while let Some((_, more)) = rest.next_if(|(_, node)| !node.kind.is_block()) {
                self.inline(more, look, &mut lead);
            }
        }
        if !lead.is_empty() {
            children.push(self.text(lead, 0., 0.));
        }
        for (at, child) in rest {
            let mut blocks = self.block(child, inside_at(at));
            // A paragraph with several pictures is apart from what is before it.
            if at > 0
                && matches!(child.kind, Kind::Paragraph { .. })
                && child.children.len() > 1
                && let Some(first) = blocks.first_mut()
            {
                first.above = ITEM_GAP;
            }
            children.extend(blocks);
        }
        Group {
            children,
            ..Group::default()
        }
    }

    fn code(&mut self, node: &Node, language: Option<&str>) -> Group {
        let style = self.style;
        let code = node.text();
        let look = Look {
            face: style.code_face(),
            color: style.foreground,
            breaks_anywhere: true,
            ..style.look()
        };
        let shown = code.strip_suffix('\n').unwrap_or(&code);
        let lines = colored(shown, language);
        let mut builder = Builder::new(Spaces::Keep {
            is_colored: lines.is_some(),
        });
        // The code is in one leaf, unless there is none.
        let origin = Spot {
            leaf: self.leaf,
            at: 0,
        };
        self.leaf += node.children.len();
        let mut at = 0;
        let plain = || vec![vec![(shown.len(), None)]];
        for line in lines.unwrap_or_else(plain) {
            for (length, styles) in line {
                let look = Look {
                    color: style.code_color(styles.as_ref()),
                    ..look
                };
                builder.text(&shown[at..at + length], look, Spot { at, ..origin });
                at += length;
            }
            if at < shown.len() {
                builder.text("\n", look, Spot { at, ..origin });
                at += 1;
            }
        }
        let text = Text {
            passage: builder.shape(self.fonts).into(),
            setting: Setting {
                face: look.face,
                line_height: None,
                side: Side::Left,
            },
        };
        let mut padding = Edges {
            top: CODE_PADDING,
            right: CODE_PADDING,
            bottom: CODE_PADDING,
            left: CODE_PADDING,
        };
        if style.density.is_narrow {
            padding.top = GLYPH_INSET + style.glyph() + GLYPH_INSET;
        } else {
            padding.right = style.button() + GLYPH_INSET;
        }
        Group {
            children: vec![Block {
                above: 0.,
                below: 0.,
                content: Content::Text(Box::new(text)),
            }],
            padding,
            surface: Some(style.code_surface),
            radius: CODE_RADIUS,
            copies: Some(Copies::Code(
                code.trim_end_matches(['\n', '\r']).to_owned().into(),
            )),
            ..Group::default()
        }
    }

    fn diagram(&mut self, node: &Node, number: usize, frame: Frame) -> Content {
        let start = Spot {
            leaf: self.leaf,
            at: 0,
        };
        self.leaf += node.children.len();
        let end = Spot {
            at: node.text().len(),
            ..start
        };
        Content::Diagram(Box::new(Diagram {
            number,
            frame,
            surface: self.style.code_surface,
            whole: (start, end),
        }))
    }

    fn formula(&mut self, node: &Node) -> Content {
        let origin = self.origin();
        let source = node.text();
        let mut look = self.style.look();
        if let Some(read) = formula(&source, true, look.face.size, self.fonts) {
            return Content::Formula(Box::new(Equation {
                rows: read.rows,
                tag: read.tag,
                color: look.color,
                origin,
            }));
        }
        look.color = self.style.formula_error;
        let mut builder = Builder::new(Spaces::Collapse);
        builder.text(&source, look, origin);
        let text = Text {
            passage: builder.shape(self.fonts).into(),
            setting: Setting {
                side: Side::Center,
                line_height: None,
                ..self.setting()
            },
        };
        Content::Group(Box::new(Group {
            children: vec![Block {
                above: 0.,
                below: 0.,
                content: Content::Text(Box::new(text)),
            }],
            padding: Edges {
                top: FORMULA_PADDING,
                right: FORMULA_PADDING,
                bottom: FORMULA_PADDING,
                left: FORMULA_PADDING,
            },
            ..Group::default()
        }))
    }

    fn table(&mut self, node: &Node, columns: usize, inside: Inside) -> Table {
        let style = self.style;
        let mut rows = Vec::new();
        let all_rows = node.children.iter().flat_map(|part| &part.children);
        let mut cells_left: usize = all_rows.map(|row| row.children.len()).sum();
        for part in &node.children {
            let is_head = part.kind == Kind::TableHead;
            for (at, row) in part.children.iter().enumerate() {
                let surface = match (is_head, at % 2) {
                    (true, _) => style.code_surface,
                    (false, 0) => style.even_row,
                    (false, _) => style.odd_row,
                };
                let cells = row
                    .children
                    .iter()
                    .map(|cell| {
                        // Only the very last cell can end the document.
                        cells_left -= 1;
                        let is_last = inside.is_last && cells_left == 0;
                        self.cell(cell, is_head, Inside { is_last, ..inside })
                    })
                    .collect();
                rows.push(Row { surface, cells });
            }
        }
        Table {
            columns,
            rows,
            border: style.border,
        }
    }

    fn cell(&mut self, node: &Node, is_head: bool, inside: Inside) -> Vec<Block> {
        let mut look = self.style.look();
        look.face.is_bold = is_head;
        if is_head {
            look.color = self.style.foreground;
        }
        let side = match node.kind {
            Kind::Cell {
                align: Align::Center,
                ..
            } => Side::Center,
            Kind::Cell {
                align: Align::Right,
                ..
            } => Side::Right,
            _ => Side::Left,
        };
        let setting = Setting {
            face: look.face,
            side,
            ..self.setting()
        };
        self.broken(node, look, setting, self.below(inside), true)
    }

    fn children(&mut self, node: &Node, look: Look, builder: &mut Builder) {
        for child in &node.children {
            self.inline(child, look, builder);
        }
    }

    fn inline(&mut self, node: &Node, mut look: Look, builder: &mut Builder) {
        let style = self.style;
        match &node.kind {
            Kind::Text(text) => {
                let origin = self.origin();
                builder.text(text, look, origin);
            }
            Kind::HardBreak => {
                let origin = self.origin();
                builder.end_line(look, origin);
            }
            Kind::SoftBreak => {
                let origin = self.origin();
                builder.text(" ", look, origin);
            }
            Kind::Strong => {
                look.face.is_bold = true;
                look.color = style.text;
                self.children(node, look, builder);
            }
            Kind::Emphasis => {
                look.face.is_italic = true;
                look.color = style.text;
                self.children(node, look, builder);
            }
            Kind::Strikethrough => {
                look.strike = Some(style.strike);
                self.children(node, look, builder);
            }
            Kind::InlineCode => {
                look.face.kind = FaceKind::Code;
                look.face.size *= style.code_scale();
                if look.link.is_none() {
                    look.color = style.foreground;
                }
                let frame = LetterFrame {
                    color: style.code_surface,
                    radius: 3.,
                    beside: 5.,
                    above: 2.,
                };
                builder.framed(frame, |builder| self.children(node, look, builder));
            }
            Kind::Link(target) => self.linked(node, target.clone(), false, look, builder),
            Kind::FoundLink(url) => {
                let target = Target {
                    url: url.clone(),
                    title: None,
                };
                self.linked(node, target, true, look, builder);
            }
            Kind::Image(target) => {
                let figure = self.figure(target, node, look.link);
                if self.pictures_break {
                    self.break_with(Content::Picture(figure), builder);
                    return;
                }
                let Figure { origin, aspect, .. } = self.found.figures[figure];
                let size = style.line_height();
                let object = Object {
                    kind: ObjectKind::Picture(figure),
                    width: size * aspect,
                    height: size,
                    margin: Margin::default(),
                    stands: Stands::InTheMiddle,
                };
                builder.object(object, look, origin);
            }
            Kind::InlineMath => self.formula_in_text(node, look, builder),
            Kind::DisplayMath => {
                let content = self.formula(node);
                self.break_with(content, builder);
            }
            _ => self.children(node, look, builder),
        }
    }

    fn break_with(&mut self, content: Content, builder: &mut Builder) {
        let before = std::mem::replace(builder, Builder::new(Spaces::Collapse));
        self.breaks.push(Break { before, content });
    }

    fn formula_in_text(&mut self, node: &Node, mut look: Look, builder: &mut Builder) {
        let origin = self.origin();
        let source = node.text();
        let Some(read) = formula(&source, false, look.face.size, self.fonts) else {
            look.color = self.style.formula_error;
            builder.text(&source, look, origin);
            return;
        };
        look.color = self.style.text;
        for (at, row) in read.rows.into_iter().enumerate() {
            if at > 0 {
                builder.end_line(look, origin);
            }
            for piece in row {
                let object = Object {
                    kind: ObjectKind::Formula(self.found.formulas.len()),
                    width: piece.width,
                    height: piece.reach.above + piece.reach.below,
                    margin: Margin::default(),
                    stands: Stands::OnTheLine {
                        above: piece.reach.above,
                    },
                };
                builder.object(object, look, origin);
                self.found.formulas.push(InText {
                    piece,
                    color: look.color,
                    origin,
                });
            }
        }
    }

    fn linked(
        &mut self,
        node: &Node,
        target: Target,
        is_found: bool,
        mut look: Look,
        builder: &mut Builder,
    ) {
        if !target.url.is_empty() {
            look.link = Some(self.link(node, target, is_found));
            look.color = self.style.link;
            look.breaks_anywhere = true;
        }
        self.children(node, look, builder);
    }

    fn link(&mut self, node: &Node, target: Target, is_found: bool) -> usize {
        self.found.links.push(Link {
            target,
            is_found,
            is_code: node
                .children
                .iter()
                .any(|child| child.kind == Kind::InlineCode),
            text: (!has_more_than_text(node)).then(|| node.text().replace('\n', " ")),
        });
        self.found.links.len() - 1
    }

    fn figure(&mut self, target: &Target, node: &Node, link: Option<usize>) -> usize {
        let origin = self.origin();
        let picture = self.pictures.get(&target.url);
        self.found.figures.push(Figure {
            aspect: picture.map_or(1., Picture::aspect),
            source: target.url.clone(),
            description: node.text().trim().to_owned(),
            link,
            origin,
        });
        self.found.figures.len() - 1
    }
}

fn quote_padding() -> Edges {
    Edges {
        top: QUOTE_PADDING,
        right: QUOTE_PADDING,
        bottom: QUOTE_PADDING,
        left: QUOTE_INDENT + QUOTE_PADDING,
    }
}

/// The margins are the browser's own, except for the one at the right.
fn checkbox(is_checked: bool) -> Object {
    Object {
        kind: ObjectKind::Checkbox { is_checked },
        width: CHECKBOX,
        height: CHECKBOX,
        margin: Margin {
            left: 4.,
            right: 6.,
            above: 3.,
            below: 3.,
        },
        stands: Stands::InTheMiddle,
    }
}

fn grouped(mut blocks: Vec<Block>) -> Content {
    if let [
        Block {
            content: Content::Text(_),
            ..
        },
    ] = blocks.as_slice()
    {
        return blocks.remove(0).content;
    }
    Content::Group(Box::new(Group {
        children: blocks,
        ..Group::default()
    }))
}

fn picture_block(figure: usize, below: f32) -> Block {
    Block {
        above: 0.,
        below,
        content: Content::Picture(figure),
    }
}

/// Whether a node is only a picture, perhaps one with a link.
fn is_picture(node: &Node) -> bool {
    match &node.kind {
        Kind::Image(_) => true,
        Kind::Link(_) => matches!(node.children.as_slice(), [only] if is_picture(only)),
        _ => false,
    }
}

fn has_more_than_text(node: &Node) -> bool {
    matches!(node.kind, Kind::Image(_) | Kind::InlineMath)
        || node.children.iter().any(has_more_than_text)
}
