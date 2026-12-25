//! The blocks of a document, and how they get into the tree.

use super::inlines::Inlines;
use super::text::*;
use super::tree::{Admonition, Builder, Kind, Task};
use super::{html, tables};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    /// `has_underline` says that its last line is the one under the text.
    Heading {
        level: u8,
        has_underline: bool,
    },
    Rule,
    Code {
        fenced: bool,
    },
    Html,
    Table {
        columns: usize,
    },
    Open(Container),
    Close(Container),
}

/// A block that holds others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Quote,
    Admonition(Admonition),
    /// A list with space around its items is loose.
    Bullets {
        is_loose: bool,
    },
    Numbers {
        start: u32,
        is_loose: bool,
    },
    Item(Option<Task>),
}

#[derive(Clone, Debug)]
pub struct Block {
    pub kind: BlockKind,
    pub lines: Vec<Line>,
}

pub fn write(text: &[u8], blocks: &[Block], spans: &mut Inlines, builder: &mut Builder) {
    // For each list and quote that is open, whether its text gets paragraphs.
    let mut loose = Vec::new();
    for Block { kind, lines } in blocks {
        match kind {
            BlockKind::Open(container) => {
                loose.extend(match container {
                    Container::Item(_) => None,
                    Container::Bullets { is_loose } | Container::Numbers { is_loose, .. } => {
                        Some(*is_loose)
                    }
                    Container::Quote | Container::Admonition(_) => Some(true),
                });
                builder.enter(match *container {
                    Container::Quote => Kind::Quote,
                    Container::Admonition(kind) => Kind::Admonition(kind),
                    Container::Bullets { .. } => Kind::Bullets,
                    Container::Numbers { start, .. } => Kind::Numbers { start },
                    Container::Item(task) => Kind::Item { task },
                });
            }
            BlockKind::Close(container) => {
                builder.leave();
                if !matches!(container, Container::Item(_)) {
                    loose.pop();
                }
            }
            BlockKind::Table { columns } if !tables::is_too_sparse(lines, *columns) => {
                builder.enter(Kind::Table { columns: *columns });
                tables::write(text, lines, *columns, spans, builder);
                builder.leave();
            }
            BlockKind::Paragraph | BlockKind::Table { .. } => {
                let has_paragraph = loose.last().is_none_or(|is_loose| *is_loose);
                if has_paragraph {
                    builder.enter(Kind::Paragraph { tight: false });
                }
                spans.write(lines, builder);
                if has_paragraph {
                    builder.leave();
                }
            }
            BlockKind::Heading { level, .. } => {
                builder.enter(Kind::Heading { level: *level });
                spans.write(lines, builder);
                builder.leave();
            }
            BlockKind::Rule => builder.leaf(Kind::Rule),
            BlockKind::Code { fenced } => write_code(text, lines, *fenced, builder),
            BlockKind::Html => {
                if let Some(url) = html::video_url(&verbatim(text, lines)) {
                    builder.video(url);
                }
            }
        }
    }
}

fn verbatim(text: &[u8], lines: &[Line]) -> Vec<u8> {
    let mut code = Vec::new();
    for line in lines {
        code.extend(std::iter::repeat_n(b' ', line.indent));
        code.extend(&text[line.beg..line.end]);
        code.push(b'\n');
    }
    code
}

fn write_code(text: &[u8], mut lines: &[Line], fenced: bool, builder: &mut Builder) {
    let mut language = None;
    if fenced {
        language = Some(language_of(text, lines[0])).filter(|name| !name.is_empty());
        lines = &lines[1..];
    } else {
        while let [first, rest @ ..] = lines
            && first.beg == first.end
        {
            lines = rest;
        }
        while let [rest @ .., last] = lines
            && last.beg == last.end
        {
            lines = rest;
        }
    }
    builder.enter(Kind::Code { language, fenced });
    builder.verbatim(&verbatim(text, lines));
    builder.leave();
}

/// The first word after a fence.
fn language_of(text: &[u8], fence: Line) -> String {
    let line = &text[fence.beg..fence.end];
    let marks = line.iter().take_while(|c| **c == line[0]).count();
    let info = &line[marks..];
    let info = &info[info.iter().take_while(|c| **c == b' ').count()..];
    let end = info.iter().position(|c| is_whitespace(*c));
    unescape(&info[..end.unwrap_or(info.len())])
}
