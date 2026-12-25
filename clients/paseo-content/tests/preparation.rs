//! Compares the steps of the preparation with Paseo's own, which `compare/record.mjs` recorded.

use paseo_content::markdown::{
    Breaks, Recognition, parse,
    prepare::{Destinations, Options, Stabilizer, normalize, prepare},
    syntax::{Extensions, outline},
};
use serde_json::Value;

mod common;
#[path = "common/preparation.rs"]
mod preparation;

#[test]
fn prepares_texts_as_paseo_does() {
    let mut lines = include_str!("original-preparation.jsonl").lines();
    let mut count = 0;
    while let (Some(case), Some(expected)) = (lines.next(), lines.next()) {
        let case: Value = serde_json::from_str(case).expect("a case");
        let expected: Value = serde_json::from_str(expected).expect("a result");
        assert_eq!(preparation::run(&case), expected, "{case}");
        count += 1;
    }
    assert!(count > 1000, "only {count} cases");
}

const PLAIN: Options = Options {
    workspace: Some("/w"),
    commands: &[],
    sigils: &['#'],
    destinations: Destinations::Workspace,
    hides_svg: false,
};

#[test]
fn deeply_nested_text_needs_little_memory_on_the_stack() {
    let work = || {
        for (piece, end) in [
            ("> ", ""),
            ("- ", ""),
            ("1. ", ""),
            ("*a ", "b*"),
            ("[", "](b)"),
            ("![", "](b)"),
            ("<b>", "</b>"),
            ("<ul><li>", "</li></ul>"),
            ("<details>", "</details>"),
            ("$$\n", ""),
            ("`` ", ""),
        ] {
            let text = piece.repeat(1000) + "text" + &end.repeat(1000);
            outline(
                &text,
                Extensions {
                    html: true,
                    tables: true,
                },
            );
            let prepared = prepare(&normalize(&text), PLAIN);
            prepared.render(|_| paseo_content::markdown::prepare::ImageState::Pending);
            Stabilizer::default().stabilize(&text);
        }
    };
    // What Apple gives to every thread but the first.
    let thread = std::thread::Builder::new().stack_size(512 * 1024);
    thread.spawn(work).expect("a thread").join().expect("texts");
}

#[test]
fn nothing_becomes_a_link_in_written_links_and_code_blocks() {
    let text = "[http://a.b](c)\n\n```\nhttp://a.b\n```\n";
    let mut document = parse(text, Breaks::Soft);
    let before = document.clone();
    Recognition::default().apply(&mut document);
    assert_eq!(document, before);
}
