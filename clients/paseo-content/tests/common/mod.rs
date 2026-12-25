//! The tree as Paseo's own reader writes it, without what follows from the rest.

use paseo_content::markdown::{Align, Kind, Node, Task};
use serde_json::{Map, Value, json};

pub fn to_json(node: &Node) -> Value {
    let mut attributes = Map::new();
    let mut set = |name: &str, value: String| {
        attributes.insert(name.to_owned(), Value::String(value));
    };
    let mut content = None;
    let kind = match &node.kind {
        Kind::Document => "Document",
        Kind::Paragraph { tight } => {
            if *tight {
                set("tight", "true".to_owned());
            }
            "Paragraph"
        }
        Kind::Heading { level } => {
            set("level", level.to_string());
            "Heading"
        }
        Kind::Quote => "Blockquote",
        Kind::Admonition(kind) => {
            set("admonitionType", kind.name().to_owned());
            "Admonition"
        }
        Kind::Bullets => "UnorderedList",
        Kind::Numbers { start } => {
            if *start != 1 {
                set("start", start.to_string());
            }
            "OrderedList"
        }
        Kind::Item { task } => {
            if let Some(task) = task {
                set("isTask", "true".to_owned());
                set("taskChecked", (*task == Task::Done).to_string());
            }
            "ListItem"
        }
        Kind::Code { language, fenced } => {
            if *fenced {
                set("fenced", "true".to_owned());
            }
            if let Some(language) = language {
                set("language", language.clone());
            }
            "CodeBlock"
        }
        Kind::Rule => "ThematicBreak",
        Kind::Table { columns } => {
            set("colCount", columns.to_string());
            "Table"
        }
        Kind::TableHead => "TableHead",
        Kind::TableBody => "TableBody",
        Kind::Row => "TableRow",
        Kind::Cell { header, align } => {
            let align = match align {
                Align::Unset => "default",
                Align::Left => "left",
                Align::Center => "center",
                Align::Right => "right",
            };
            set("align", align.to_owned());
            if *header {
                "TableHeaderCell"
            } else {
                "TableCell"
            }
        }
        Kind::Video { url } => {
            set("url", url.clone());
            "Video"
        }
        Kind::DisplayMath => "LatexMathDisplay",
        Kind::Text(text) => {
            content = Some(text.clone());
            "Text"
        }
        Kind::HardBreak => "LineBreak",
        Kind::SoftBreak => "SoftBreak",
        Kind::Strong => "Strong",
        Kind::Emphasis => "Emphasis",
        Kind::Strikethrough => "Strikethrough",
        Kind::Spoiler => "Spoiler",
        Kind::InlineCode => "Code",
        Kind::InlineMath => "LatexMathInline",
        Kind::FoundLink(url) => {
            set("recognizedLink", "true".to_owned());
            set("url", url.clone());
            "Link"
        }
        Kind::Link(target) | Kind::Image(target) => {
            if !target.url.is_empty() {
                set("url", target.url.clone());
            }
            if let Some(title) = &target.title {
                set("title", title.clone());
            }
            if matches!(node.kind, Kind::Link(_)) {
                "Link"
            } else {
                "Image"
            }
        }
    };
    let mut result = json!([kind]);
    let parts = result.as_array_mut().expect("a list");
    if !attributes.is_empty() {
        parts.push(Value::Object(attributes));
    }
    if let Some(content) = content {
        parts.push(Value::String(content));
    }
    if !node.children.is_empty() {
        parts.push(node.children.iter().map(to_json).collect());
    }
    result
}
