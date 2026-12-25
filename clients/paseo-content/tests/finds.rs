//! The original tests the same in `chat-find/ranges.browser.test.ts`.

use paseo_content::markdown::copy::{Spot, count_leaves};
use paseo_content::markdown::find::Query;
use paseo_content::markdown::{Breaks, Kind, Node, parse};

fn leaf_text(node: &Node, spot: Spot) -> &str {
    match &node.leaf(spot.leaf).expect("a leaf").kind {
        Kind::Text(text) => text,
        Kind::SoftBreak => " ",
        Kind::Admonition(kind) => kind.title(),
        kind => panic!("a match in {kind:?}"),
    }
}

/// What the matches say.
fn found(source: &str, query: &str) -> Vec<String> {
    let node = parse(source, Breaks::Soft);
    let query = Query::new(query).expect("something to look for");
    let said = |range: std::ops::Range<Spot>| {
        (range.start.leaf..=range.end.leaf)
            .filter(|leaf| {
                let kind = &node.leaf(*leaf).unwrap().kind;
                !matches!(kind, Kind::InlineMath | Kind::Image(_) | Kind::HardBreak)
            })
            .map(|leaf| {
                let text = leaf_text(&node, Spot { leaf, at: 0 });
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
                &text[start..end]
            })
            .collect()
    };
    query.in_document(&node).into_iter().map(said).collect()
}

#[test]
fn finds_a_text_across_its_marks() {
    let source = "İ😀hello **world**; Hello *World*.\n\nanother paragraph";
    assert_eq!(found(source, "hello world"), ["hello world", "Hello World"]);
    assert!(found(source, ".another").is_empty());
}

#[test]
fn any_space_fits_between_words() {
    let source = "[hello & world](https://example.com/hidden)\nline";
    assert!(found(source, "hidden").is_empty());
    assert_eq!(found(source, "  world   line "), ["world line"]);
    assert!(found("onetwo", "one two").is_empty());
}

#[test]
fn code_is_a_block_and_all_signs_are_letters() {
    let source = "first\n\nsecond\n\n```\nconst a.b\nline\n```\n";
    assert!(found(source, "firstsecond").is_empty());
    assert_eq!(found(source, "a.b"), ["a.b"]);
    assert_eq!(found(source, "a.b line"), ["a.b\nline"]);
    assert!(found(source, "a.c").is_empty());
}

#[test]
fn blocks_in_items_and_tables_end_a_match() {
    let source = "- one\n  - two\n- three\n\n| a | b |\n|---|---|\n| c | d |\n";
    for across in ["one two", "onetwo", "two three", "ab", "a b", "cd"] {
        assert!(found(source, across).is_empty(), "{across}");
    }
    assert_eq!(found(source, "two"), ["two"]);
    assert_eq!(found(source, "D"), ["d"]);
}

#[test]
fn pictures_are_not_searched() {
    let source = "before ![alpha](https://example.com/a.png) after\n\nnext";
    assert!(found(source, "alpha").is_empty());
    assert_eq!(found(source, "AFTER"), ["after"]);
    assert_eq!(found(source, "next"), ["next"]);
    // The picture is one leaf, and its description none.
    assert_eq!(count_leaves(&parse(source, Breaks::Soft)), 4);
}

#[test]
fn matches_do_not_overlap() {
    let query = Query::new("aa").unwrap();
    assert_eq!(query.in_text("aaaaa"), [0..2, 2..4]);
}

#[test]
fn letters_are_the_same_in_all_their_forms() {
    let is_there = |query: &str, text: &str| !Query::new(query).unwrap().in_text(text).is_empty();
    assert!(is_there("ΟΔΟΣ", "οδος"));
    assert!(is_there("straẞe", "STRAßE"));
    assert!(!is_there("strasse", "Straße"));
    assert!(is_there("K", "\u{212a}"));
    assert!(!is_there("i", "ı"));
    assert!(!is_there("i", "İ"));
}

#[test]
fn nothing_is_nothing_to_look_for() {
    assert_eq!(Query::new(" \t\u{a0}"), None);
}
