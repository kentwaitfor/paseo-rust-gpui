//! Compares with what the original app made of the same files. `compare/record-html-preview.mjs` wrote it.

use paseo_html_preview::{Document, Goes};
use serde_json::Value;

#[test]
fn pages_and_addresses_are_those_of_the_original() {
    let mut count = 0;
    for line in include_str!("original-pages.jsonl").lines() {
        let story: Value = serde_json::from_str(line).unwrap();
        let text = |name: &str| story[name].as_str();
        count += 1;
        if let Some(html) = text("html") {
            let document = Document::new(html);
            assert_eq!(Some(document.text()), text("page"));
            assert_eq!(Some(&*document.address()), text("address"));
            continue;
        }
        let address = text("goes").unwrap();
        let kind = match Goes::to(address) {
            Goes::ToStart => "initialDocument",
            Goes::Within => "fragment",
            Goes::Away => "blocked",
        };
        assert_eq!(Some(kind), text("kind"), "{address}");
    }
    assert_eq!(count, 24);
}

/// The original counts the letters of the address, and shows one that is as long as it may be.
#[test]
fn a_page_can_be_too_large_for_the_app_on_desktops() {
    let empty = Document::new("").address().len();
    let fits = "a".repeat(2 * 1024 * 1024 - empty);
    assert!(!Document::new(&fits).is_too_large_for_desktops());
    assert!(Document::new(&(fits + "a")).is_too_large_for_desktops());
}
