//! Does one step of the preparation of a text and writes the result as `compare/preparation.mjs` does for Paseo.

use std::{ops::Range, time::Duration};

use paseo_content::{
    changes,
    links::{
        Context, FileTarget, Finder, Link, PicturePlace, classify, looks_like_file, picture_place,
    },
    markdown::{
        Breaks, parse,
        prepare::{
            Destinations, Growth, ImageState, Options, PENDING_IMAGE, Prepared, Splitter,
            Stabilizer, adapt, blocks, normalize, prepare,
        },
        reveal::Reveal,
        syntax::{Extensions, Kind, NodeId, Tree, outline},
    },
};
use serde_json::{Value, json};

use super::common;

#[path = "page.rs"]
mod page;

/// `case` holds the step, its options and the text.
pub fn run(case: &Value) -> Value {
    let [step, options, text] = case.as_array().expect("a list").as_slice() else {
        panic!("a case has three parts");
    };
    let text = text.as_str().expect("a text");
    match step.as_str().expect("a step") {
        "outline" => outlined(text, options),
        "math" => {
            let adapted = adapt(text);
            json!([
                adapted.source,
                Places::new(&adapted.source).ranges(&adapted.math)
            ])
        }
        "blocks" => {
            let places = Places::new(text);
            blocks(text)
                .iter()
                .map(|block| json!([places.at(block.start), block.end.map(|end| places.at(end))]))
                .collect()
        }
        "html" => json!(normalize(text)),
        "find" => Places::new(text).ranges(&finder(options).find(text)),
        "classify" => classified(text, options),
        "picture" => {
            let option = |name: &str| options[name].as_str();
            match picture_place(text, option("folder"), option("workspace")) {
                None => Value::Null,
                Some(PicturePlace::Address(address)) => json!(address),
                Some(PicturePlace::File { folder, path }) => json!([folder, path]),
            }
        }
        "source" => source(text, options),
        "show" => {
            let prepared = prepared(text, options);
            let mut document = parse(&rendered(&prepared), Breaks::Soft);
            prepared.links.apply(&mut document);
            common::to_json(&document)
        }
        "stream" => stream(text),
        "unified" => changed(&changes::parse(text)),
        "compared" => {
            let (before, after) = text.split_once('\0').expect("two texts");
            changed(&changes::compare(before, after))
        }
        "reveal" => revealed(text, options),
        "page" => page::run(options),
        step => panic!("no such step: {step}"),
    }
}

/// Places in a text as Paseo counts them, in UTF-16 units.
struct Places(Vec<usize>);

impl Places {
    fn new(text: &str) -> Self {
        let mut places = vec![0; text.len() + 1];
        let mut place = 0;
        for (index, c) in text.char_indices() {
            places[index] = place;
            place += c.len_utf16();
        }
        places[text.len()] = place;
        Self(places)
    }

    fn at(&self, byte: usize) -> usize {
        self.0[byte]
    }

    fn ranges(&self, ranges: &[Range<usize>]) -> Value {
        ranges
            .iter()
            .map(|range| json!([self.at(range.start), self.at(range.end)]))
            .collect()
    }
}

fn outlined(text: &str, options: &Value) -> Value {
    let extensions = Extensions {
        html: options["html"] == true,
        tables: options["tables"] == true,
    };
    node(&outline(text, extensions), Tree::ROOT, &Places::new(text))
}

fn node(tree: &Tree, id: NodeId, places: &Places) -> Value {
    let node_ = tree.get(id);
    let (kind, more) = match &node_.kind {
        Kind::Root => ("root", None),
        Kind::Paragraph => ("paragraph", None),
        Kind::Heading(level) => ("heading", Some(json!(level))),
        Kind::ThematicBreak => ("thematicBreak", None),
        Kind::Quote => ("blockquote", None),
        Kind::List { start } => ("list", Some(json!([start.is_some(), start]))),
        Kind::ListItem => ("listItem", None),
        Kind::Code(text) => ("code", Some(json!(text))),
        Kind::Html(text) => ("html", Some(json!(text))),
        Kind::Definition { label, target } => {
            ("definition", Some(json!([label, target.url, target.title])))
        }
        Kind::Table => ("table", None),
        Kind::TableRow => ("tableRow", None),
        Kind::TableCell => ("tableCell", None),
        Kind::Text(text) => ("text", Some(json!(text))),
        Kind::Emphasis => ("emphasis", None),
        Kind::Strong => ("strong", None),
        Kind::InlineCode(text) => ("inlineCode", Some(json!(text))),
        Kind::Break => ("break", None),
        Kind::Link(target) => ("link", Some(json!([target.url, target.title]))),
        Kind::Image { alt, target } => ("image", Some(json!([alt, target.url, target.title]))),
        Kind::LinkReference { label } => ("linkReference", Some(json!(label))),
        Kind::ImageReference { alt, label } => ("imageReference", Some(json!([alt, label]))),
    };
    let mut value = vec![
        json!(kind),
        json!(places.at(node_.range.start)),
        json!(places.at(node_.range.end)),
    ];
    value.extend(more);
    if !node_.children.is_empty() {
        value.push(
            node_
                .children
                .iter()
                .map(|&child| node(tree, child, places))
                .collect(),
        );
    }
    Value::Array(value)
}

fn finder(options: &Value) -> Finder {
    Finder {
        is_https_only: options["https"] == true,
        sigils: options["sigils"]
            .as_str()
            .expect("a text")
            .chars()
            .collect(),
    }
}

fn classified(text: &str, options: &Value) -> Value {
    let context = Context {
        workspace: options["workspace"].as_str(),
        folder: options["folder"].as_str(),
        is_written_link: options["written"] == true,
        is_address: options["address"] == true,
    };
    let target = |target: FileTarget| {
        json!([
            target.raw,
            target.path,
            target.lines.start,
            target.lines.end
        ])
    };
    let link = match classify(text, context) {
        None => Value::Null,
        Some(Link::External) => json!("external"),
        Some(Link::File(file)) => json!(["file", target(file)]),
        Some(Link::MaybeFile(file)) => json!(["maybe", target(file)]),
    };
    json!([link, looks_like_file(text)])
}

fn prepared(text: &str, options: &Value) -> Prepared {
    let commands: Vec<String> =
        serde_json::from_value(options["commands"].clone()).expect("a list");
    prepare(
        text,
        Options {
            workspace: options["workspace"].as_str(),
            commands: &commands,
            sigils: &finder(options).sigils,
            destinations: if options["https"] == true {
                Destinations::Https
            } else {
                Destinations::Workspace
            },
            hides_svg: options["hidesSvg"] == true,
        },
    )
}

/// Its images are loaded or not depending on the length of their address.
fn rendered(prepared: &Prepared) -> String {
    prepared
        .render(|source| match source.len() % 4 {
            0 => ImageState::Ready(None),
            1 => ImageState::Ready(Some("blob:x y")),
            2 => ImageState::Pending,
            _ => ImageState::Unavailable,
        })
        .replace(PENDING_IMAGE, "PENDING")
}

fn source(text: &str, options: &Value) -> Value {
    let prepared = prepared(text, options);
    let images: Vec<_> = prepared
        .images
        .iter()
        .map(|image| {
            let title = image.title.as_ref().filter(|title| !title.is_empty());
            json!([image.source, image.alt, title])
        })
        .collect();
    json!([rendered(&prepared), images])
}

/// What is shown of a text that comes in lumps, after each of them and after each frame.
fn changed(lines: &[changes::Line]) -> Value {
    let line = |line: &changes::Line| {
        let kind = match line.kind {
            changes::Kind::Added => "add",
            changes::Kind::Removed => "remove",
            changes::Kind::Context => "context",
            changes::Kind::Header => "header",
        };
        json!([
            kind,
            line.text,
            Places::new(&line.text).ranges(&line.changed)
        ])
    };
    lines.iter().map(line).collect()
}

fn revealed(text: &str, options: &Value) -> Value {
    let numbers = |list: &Value| -> Vec<u64> {
        let list = list.as_array().expect("a list").iter();
        list.map(|number| number.as_u64().expect("a number"))
            .collect()
    };
    let mut reveal = Reveal::new("");
    let mut shown = Vec::new();
    let (mut end, mut now) = (0, 0);
    for (lump, frames) in options["lumps"]
        .as_array()
        .expect("lumps")
        .iter()
        .map(|lump| {
            (
                lump[0].as_u64().expect("a number") as usize,
                numbers(&lump[1]),
            )
        })
    {
        end += text[end..]
            .chars()
            .take(lump)
            .map(char::len_utf8)
            .sum::<usize>();
        reveal.set_text(&text[..end], Growth::Growing);
        shown.push(reveal.shown().to_owned());
        for wait in frames {
            now += wait;
            if !reveal.is_settled() {
                reveal.advance(Duration::from_millis(now));
            }
            shown.push(reveal.shown().to_owned());
        }
    }
    reveal.set_text(text, Growth::Complete);
    shown.push(reveal.shown().to_owned());
    json!(shown)
}

/// Reads a text as it grows, one character after the other, and then without its start.
fn stream(text: &str) -> Value {
    let mut splitter = Splitter::default();
    let (mut whole, mut tail) = (Stabilizer::default(), Stabilizer::default());
    let start = text.chars().next().map_or(0, char::len_utf8);
    let ends = text.char_indices().map(|(index, c)| index + c.len_utf8());
    let step = if text.len() > 2000 { 97 } else { 1 };
    ends.step_by(step)
        .map(|end| &text[..end])
        .chain([text, &text[start..]])
        .map(|text| {
            let split = splitter.split(text);
            json!([
                whole.stabilize(text),
                split.head,
                tail.stabilize(split.tail)
            ])
        })
        .collect()
}
