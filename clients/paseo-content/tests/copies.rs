//! Selects what `clients/compare/markdown-copies.ts` selected in the original, and copies it.

use paseo_content::markdown::copy::{Spot, selection};
use paseo_content::markdown::prepare::{ImageState, Options, prepare};
use paseo_content::markdown::{Breaks, Kind, Node, parse};
use serde_json::Value;

fn shown(source: &str) -> Node {
    let prepared = prepare(source, Options::default());
    let mut node = parse(&prepared.render(|_| ImageState::Pending), Breaks::Hard);
    prepared.links.apply(&mut node);
    node
}

/// The text of each leaf as the original's page has it.
fn leaves(node: &Node, into: &mut Vec<String>) {
    if node.is_leaf() {
        into.push(match &node.kind {
            Kind::Text(text) => text.clone(),
            Kind::Admonition(kind) => kind.title().to_owned(),
            _ => String::new(),
        });
    }
    if !node.has_more_leaves() {
        return;
    }
    let first = into.len();
    node.children.iter().for_each(|child| leaves(child, into));
    if matches!(node.kind, Kind::Code { .. })
        && let Some(last) = into[first..].last_mut()
        && last.ends_with('\n')
    {
        last.pop();
    }
}

fn spot(leaves: &[String], place: &Value) -> Spot {
    let mut rest = place[0].as_u64().unwrap() as usize;
    let is_end = place[1] == "end";
    for (leaf, text) in leaves.iter().enumerate() {
        let length = text.encode_utf16().count();
        if length > 0 && (rest < length || rest == length && is_end) {
            let mut at = 0;
            for c in text.chars() {
                if rest == 0 {
                    break;
                }
                rest -= c.len_utf16();
                at += c.len_utf8();
            }
            return Spot { leaf, at };
        }
        rest -= length;
    }
    panic!("a place after the end");
}

fn compare(recorded: &str) -> (usize, Vec<String>) {
    let (mut count, mut differ) = (0, Vec::new());
    for line in recorded.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let source = case["source"].as_str().unwrap();
        let node = shown(source);
        let mut said = Vec::new();
        leaves(&node, &mut said);
        if said.concat() != case["said"] {
            differ.push(format!("shows {:?}\n  not {}", said.concat(), case["said"]));
            continue;
        }
        for copy in case["copies"].as_array().unwrap() {
            count += 1;
            let range = spot(&said, &copy["from"])..spot(&said, &copy["to"]);
            let copied = selection(&node, range.clone());
            if copied.as_deref() != copy["copied"].as_str() {
                differ.push(format!(
                    "{source}\n---- {range:?} is\n{}\n---- not\n{}\n====\n",
                    copied.unwrap_or_default(),
                    copy["copied"].as_str().unwrap_or("nothing"),
                ));
            }
        }
    }
    (count, differ)
}

#[test]
fn a_selection_is_copied_as_in_the_original() {
    let (count, differ) = compare(include_str!("original-copies.jsonl"));
    assert!(
        differ.is_empty(),
        "{} of {count} differ:\n{}",
        differ.len(),
        differ.concat()
    );
}

/// `COPIES=<file> cargo test -p paseo-content --test copies -- --ignored`
#[test]
#[ignore = "needs a file that markdown-copies.ts made"]
fn more_selections_are_copied_as_in_the_original() {
    let file = std::env::var("COPIES").expect("a file");
    let (count, differ) = compare(&std::fs::read_to_string(file).unwrap());
    assert!(
        differ.is_empty(),
        "{} of {count} differ:\n{}",
        differ.len(),
        differ.concat()
    );
}
