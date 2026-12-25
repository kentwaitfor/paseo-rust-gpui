//! The elements that a document consists of on the original's page.

use std::ops::Range;

use super::Spot;
use crate::links::Address;
use crate::markdown::prepare::PENDING_LINK;
use crate::markdown::{Admonition, Align, Kind, Node, Target, Task};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tag {
    /// It has no meaning of its own.
    Plain,
    Paragraph,
    Heading(u8),
    Quote,
    Admonition(Admonition),
    Bullets,
    Numbers {
        start: i64,
    },
    /// With its number in a numbered list.
    Item(Option<i64>),
    CodeBlock(Option<String>),
    Code,
    Rule,
    Break,
    Image {
        url: String,
        description: String,
    },
    Strong,
    Emphasis,
    Strikethrough,
    Table,
    Head,
    Body,
    Row,
    HeadCell(Align),
    Cell(Align),
    Link(Target),
    /// A link that nobody wrote as one.
    FoundLink,
    Math {
        source: String,
        is_block: bool,
    },
    Checkbox(Task),
}

impl Tag {
    pub fn is_block(&self) -> bool {
        matches!(
            self,
            Self::Paragraph
                | Self::Heading(_)
                | Self::Quote
                | Self::Admonition(_)
                | Self::Bullets
                | Self::Numbers { .. }
                | Self::Item(_)
                | Self::CodeBlock(_)
                | Self::Rule
        ) || self.is_table()
    }

    pub fn is_table(&self) -> bool {
        matches!(
            self,
            Self::Table | Self::Head | Self::Body | Self::Row | Self::HeadCell(_) | Self::Cell(_)
        )
    }

    /// Whether it holds nothing and still shows something.
    pub fn is_void(&self) -> bool {
        matches!(
            self,
            Self::Rule | Self::Break | Self::Image { .. } | Self::Checkbox(_)
        )
    }

    pub fn is_list(&self) -> bool {
        matches!(self, Self::Bullets | Self::Numbers { .. })
    }
}

#[derive(Clone, Debug)]
pub struct Element {
    pub tag: Tag,
    pub parts: Vec<Part>,
    pub leaves: Range<usize>,
}

#[derive(Clone, Debug)]
pub enum Part {
    /// Which text of the page.
    Text(usize),
    Element(Element),
}

/// What a leaf of the document shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leaf {
    Text(usize),
    Object,
    /// Lines, and breaks between them. The original forgets that they can be seen.
    Line,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub parts: Vec<Part>,
    pub texts: Vec<String>,
    leaves: Vec<Leaf>,
    /// Which leaf each text is.
    text_leaves: Vec<usize>,
}

impl Page {
    pub fn of(document: &Node) -> Self {
        let mut page = Self::default();
        page.parts = page.children(document, Within::Selection);
        page
    }

    /// Everything in a node. Admonitions keep their marks here, because all of them is there.
    pub fn of_contents(node: &Node) -> Self {
        let mut page = Self::default();
        page.parts = page.children(node, Within::Quote);
        page
    }

    pub fn with(self, parts: Vec<Part>) -> Self {
        Self { parts, ..self }
    }

    pub fn add_text(&mut self, text: impl Into<String>) -> Part {
        self.texts.push(text.into());
        Part::Text(self.texts.len() - 1)
    }

    /// Whether anything can be seen between two places.
    pub fn shows_something(&self, range: Range<Spot>) -> bool {
        if range.is_empty() {
            return false;
        }
        let last = range.end.leaf.min(self.leaves.len().saturating_sub(1));
        (range.start.leaf..=last).any(|leaf| match self.leaves[leaf] {
            Leaf::Object => {
                let at = Spot { leaf, at: 0 };
                range.start <= at && at < range.end
            }
            Leaf::Line => false,
            Leaf::Text(text) => !clip(&self.texts[text], leaf, &range).is_empty(),
        })
    }

    pub fn text_in(&self, range: &Range<Spot>) -> String {
        let leaves = self.leaves.iter().enumerate();
        let texts = leaves.filter_map(|(leaf, kind)| match kind {
            Leaf::Text(text) => Some(clip(&self.texts[*text], leaf, range)),
            Leaf::Object | Leaf::Line => None,
        });
        texts.collect()
    }

    /// Leaves only what is in the range of a text.
    pub fn clip(&mut self, text: usize, range: &Range<Spot>) {
        self.texts[text] = clip(&self.texts[text], self.text_leaves[text], range).to_owned();
    }

    fn leaf_text(&mut self, text: &str) -> Part {
        self.text_leaves.push(self.leaves.len());
        self.leaves.push(Leaf::Text(self.texts.len()));
        self.add_text(text)
    }

    fn children(&mut self, node: &Node, within: Within) -> Vec<Part> {
        node.children
            .iter()
            .map(|child| self.part(child, within))
            .collect()
    }

    fn element(&mut self, tag: Tag, fill: impl FnOnce(&mut Self) -> Vec<Part>) -> Part {
        let start = self.leaves.len();
        let parts = fill(self);
        Part::Element(Element {
            tag,
            parts,
            leaves: start..self.leaves.len(),
        })
    }

    fn object(&mut self, tag: Tag) -> Part {
        let leaf = match tag {
            Tag::Rule | Tag::Break => Leaf::Line,
            _ => Leaf::Object,
        };
        self.element(tag, |page| {
            page.leaves.push(leaf);
            Vec::new()
        })
    }

    fn part(&mut self, node: &Node, within: Within) -> Part {
        let tag = match &node.kind {
            Kind::Text(text) => return self.leaf_text(text),
            Kind::SoftBreak => return self.leaf_text(" "),
            Kind::HardBreak => return self.object(Tag::Break),
            Kind::Rule => return self.object(Tag::Rule),
            Kind::Image(target) => {
                let description = node.text().trim().to_owned();
                return self.object(Tag::Image {
                    url: target.url.clone(),
                    description,
                });
            }
            Kind::InlineMath => {
                let source = format!("${}$", node.text());
                return self.object(Tag::Math {
                    source,
                    is_block: false,
                });
            }
            Kind::DisplayMath => {
                let source = format!("$$\n{}\n$$", node.text());
                return self.object(Tag::Math {
                    source,
                    is_block: true,
                });
            }
            Kind::Video { .. } => return self.object(Tag::Plain),
            Kind::Admonition(kind) => {
                let tag = match within {
                    Within::Quote => Tag::Admonition(*kind),
                    Within::Selection => Tag::Plain,
                };
                return self.element(tag, |page| {
                    let title = page.leaf_text(kind.title());
                    let title = (within == Within::Selection).then_some(title);
                    title
                        .into_iter()
                        .chain(page.children(node, within))
                        .collect()
                });
            }
            Kind::Code { language, .. } => return self.code_block(node, language.as_deref()),
            Kind::Item { task: Some(task) } => {
                return self.element(Tag::Item(None), |page| {
                    let checkbox = page.element(Tag::Checkbox(*task), |_| Vec::new());
                    std::iter::once(checkbox)
                        .chain(page.item(node, within))
                        .collect()
                });
            }
            Kind::Item { task: None } => {
                return self.element(Tag::Item(None), |page| page.item(node, within));
            }
            Kind::Document | Kind::Spoiler => Tag::Plain,
            Kind::Paragraph { .. } => Tag::Paragraph,
            Kind::Heading { level } => Tag::Heading(*level),
            Kind::Quote => Tag::Quote,
            Kind::Bullets => Tag::Bullets,
            Kind::Numbers { start } => Tag::Numbers {
                start: i64::from(*start),
            },
            Kind::Table { .. } => Tag::Table,
            Kind::TableHead => Tag::Head,
            Kind::TableBody => Tag::Body,
            Kind::Row => Tag::Row,
            Kind::Cell {
                header: true,
                align,
            } => Tag::HeadCell(*align),
            Kind::Cell {
                header: false,
                align,
            } => Tag::Cell(*align),
            Kind::Strong => Tag::Strong,
            Kind::Emphasis => Tag::Emphasis,
            Kind::Strikethrough => Tag::Strikethrough,
            Kind::InlineCode => Tag::Code,
            Kind::Link(target) if can_open(&target.url) => Tag::Link(target.clone()),
            Kind::FoundLink(url) if can_open(url) => Tag::FoundLink,
            Kind::Link(_) | Kind::FoundLink(_) => Tag::Plain,
        };
        self.element(tag, |page| page.children(node, within))
    }

    /// The first paragraph of an item is no paragraph of its own on the page.
    fn item(&mut self, node: &Node, within: Within) -> Vec<Part> {
        let mut parts = Vec::with_capacity(node.children.len());
        for (at, child) in node.children.iter().enumerate() {
            if at == 0 && matches!(child.kind, Kind::Paragraph { .. }) {
                parts.push(self.element(Tag::Plain, |page| page.children(child, within)));
            } else {
                parts.push(self.part(child, within));
            }
        }
        parts
    }

    fn code_block(&mut self, node: &Node, language: Option<&str>) -> Part {
        let language = language.and_then(|language| language.split_whitespace().next());
        self.element(Tag::CodeBlock(language.map(str::to_owned)), |page| {
            let code = page.element(Tag::Code, |page| {
                let texts = node.children.iter().filter_map(|child| match &child.kind {
                    Kind::Text(text) => Some(text),
                    _ => None,
                });
                let texts: Vec<_> = texts.collect();
                let last = texts.len().saturating_sub(1);
                let shown = |(at, text): (usize, &&String)| {
                    let end = if at == last {
                        text.strip_suffix('\n')
                    } else {
                        None
                    };
                    page.leaf_text(end.unwrap_or(text))
                };
                texts.iter().enumerate().map(shown).collect()
            });
            vec![code]
        })
    }
}

/// What is copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Within {
    Selection,
    Quote,
}

fn can_open(url: &str) -> bool {
    !url.is_empty() && url != PENDING_LINK && Address::of(url) != Address::Blocked
}

/// The part of a leaf's text that is in a range.
fn clip<'a>(text: &'a str, leaf: usize, range: &Range<Spot>) -> &'a str {
    if leaf < range.start.leaf || leaf > range.end.leaf {
        return "";
    }
    let start = if leaf == range.start.leaf {
        range.start.at
    } else {
        0
    };
    let end = if leaf == range.end.leaf {
        range.end.at
    } else {
        text.len()
    };
    text.get(start.min(text.len())..end.min(text.len()))
        .unwrap_or_default()
}
