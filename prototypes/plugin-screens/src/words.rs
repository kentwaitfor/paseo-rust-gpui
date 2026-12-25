//! Draws text. A text and the texts inside it are one run of words that wrap together.

use std::ops::Range;
use std::sync::LazyLock;

use gpui::prelude::*;
use gpui::{
    AnyElement, Font, FontWeight, Pixels, SharedString, StrikethroughStyle, StyledText, TextRun,
    UnderlineStyle, Window, div, px,
};

use crate::style::WordStyle;
use crate::tree::{Kind, NodeId, Props, Tree};

/// Of React Native for the web.
const FONT_SIZE: Pixels = px(14.);

/// A part of a text that looks the same.
struct Part {
    words: String,
    style: WordStyle,
}

impl Part {
    fn run(&self) -> TextRun {
        let style = &self.style;
        let thickness = px(1.);
        TextRun {
            len: self.words.len(),
            font: font(style),
            color: style.color.unwrap_or_else(gpui::black),
            background_color: style.background,
            underline: (style.underline == Some(true)).then(|| UnderlineStyle {
                thickness,
                ..Default::default()
            }),
            strikethrough: (style.strike == Some(true)).then(|| StrikethroughStyle {
                thickness,
                ..Default::default()
            }),
        }
    }
}

/// The font of the interface. `FONT` names another one, so that pictures of both sides have the same.
pub fn family() -> SharedString {
    static FAMILY: LazyLock<SharedString> = LazyLock::new(|| {
        std::env::var("FONT").map_or(".SystemUIFont".into(), SharedString::from)
    });
    FAMILY.clone()
}

pub fn font(style: &WordStyle) -> Font {
    let system = family();
    Font {
        family: match &style.family {
            Some(family) if std::env::var_os("FONT").is_none() => family.clone(),
            _ => system.clone(),
        },
        weight: style.weight.unwrap_or(FontWeight::NORMAL),
        style: style.style.unwrap_or_default(),
        ..gpui::font(system)
    }
}

pub fn size(style: &WordStyle) -> Pixels {
    style.size.unwrap_or(FONT_SIZE)
}

/// How far a font goes above and below its line. A browser rounds both where no height is given.
fn extent(style: &WordStyle, window: &Window) -> (Pixels, Pixels) {
    let system = window.text_system();
    let (font, size) = (system.resolve_font(&font(style)), size(style));
    let up = system.ascent(font, size).round();
    (up, system.descent(font, size).abs().round())
}

pub fn line_height(style: &WordStyle, window: &Window) -> Pixels {
    let (up, down) = extent(style, window);
    style.line_height.unwrap_or(up + down)
}

pub fn draw(tree: &Tree, id: NodeId, props: &Props, window: &Window) -> gpui::Div {
    let mut parts = Vec::new();
    gather(tree, id, &props.style.words, &mut parts);
    let own = &props.style.words;
    let has_sizes = parts.iter().any(|part| part.style.size != own.size);
    let element = div()
        .text_size(size(own))
        .line_height(line_height(own, window))
        .when_some(own.align, |element, align| element.text_align(align));
    // GPUI draws all of a text in one size.
    if has_sizes {
        return element.child(flow(&parts, window));
    }
    let element = match props.lines {
        Some(1) => element.truncate(),
        Some(lines) => element.line_clamp(lines).text_ellipsis(),
        None => element,
    };
    let runs = parts.iter().map(Part::run).collect();
    let words: String = parts.into_iter().map(|part| part.words).collect();
    element.child(StyledText::new(words).with_runs(runs))
}

/// A text with several sizes: each word is an element of its own, and they stand on one line. It costs an element for each
/// word. It can't end in three dots, and a word that changes its size in the middle may wrap there.
fn flow(parts: &[Part], window: &Window) -> AnyElement {
    let highest = parts
        .iter()
        .map(|part| extent(&part.style, window).0)
        .fold(px(0.), Pixels::max);
    let words = parts.iter().flat_map(|part| {
        let up = extent(&part.style, window).0;
        cut(&part.words).into_iter().map(move |range| {
            let word = Part {
                words: part.words[range].into(),
                style: part.style.clone(),
            };
            let run = word.run();
            div()
                .mt(highest - up)
                .text_size(size(&word.style))
                .line_height(line_height(&word.style, window))
                .whitespace_nowrap()
                .child(StyledText::new(word.words).with_runs(vec![run]))
        })
    });
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .children(words)
        .into_any_element()
}

/// Where the words are, each with the space after it.
fn cut(words: &str) -> Vec<Range<usize>> {
    let mut at = 0;
    let ranges = words.split_inclusive(' ').map(|word| {
        let range = at..at + word.len();
        at = range.end;
        range
    });
    ranges.collect()
}

fn gather(tree: &Tree, id: NodeId, style: &WordStyle, parts: &mut Vec<Part>) {
    let children = tree.node(id).into_iter().flat_map(|node| &node.children);
    for child in children {
        let Some(node) = tree.node(*child).filter(|node| !node.hidden) else {
            continue;
        };
        match &node.kind {
            Some(Kind::Words(words)) => parts.push(Part {
                words: match style.letters {
                    Some(letters) => letters.change(words),
                    None => words.to_string(),
                },
                style: style.clone(),
            }),
            Some(Kind::Text(props)) => {
                gather(tree, *child, &props.style.words.over(style), parts);
            }
            _ => eprintln!("[unsupported] something other than text inside a text"),
        }
    }
}
