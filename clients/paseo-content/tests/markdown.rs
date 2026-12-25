//! Compares the trees with the ones of Paseo's own reader, which `compare/record.mjs` recorded.

use paseo_content::markdown::{Breaks, Node, parse};
use serde_json::Value;

mod common;

#[test]
fn reads_markdown_as_paseo_does() {
    let recorded: Value =
        serde_json::from_str(include_str!("original-markdown.json")).expect("a recording");
    for case in recorded.as_array().expect("a list") {
        let breaks = if case[0] == "hard" {
            Breaks::Hard
        } else {
            Breaks::Soft
        };
        let text = case[1].as_str().expect("a text");
        assert_eq!(
            common::to_json(&parse(text, breaks)),
            case[2],
            "{breaks:?} breaks in {text:?}"
        );
    }
}

fn depth(node: &Node) -> usize {
    1 + node.children.iter().map(depth).max().unwrap_or(0)
}

#[test]
fn deeply_nested_text_needs_little_memory_on_the_stack() {
    let work = || {
        for (piece, end) in [
            ("> ", ""),
            ("- ", ""),
            ("1. ", ""),
            ("*a ", "b*"),
            ("**a ", "b**"),
            ("[", "](b)"),
            ("![", "](b)"),
        ] {
            let text = piece.repeat(5000) + "text" + &end.repeat(5000);
            let document = parse(&text, Breaks::Soft);
            assert!(depth(&document) < 220, "{piece}");
            assert!(document.text().contains("text"), "{piece}");
        }
    };
    // What Apple gives to every thread but the first.
    let thread = std::thread::Builder::new().stack_size(512 * 1024);
    thread.spawn(work).expect("a thread").join().expect("trees");
}

#[test]
fn an_empty_text_is_an_empty_document() {
    assert_eq!(parse("", Breaks::Soft), Node::empty());
}
