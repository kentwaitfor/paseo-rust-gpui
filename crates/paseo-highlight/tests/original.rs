//! Compares with what Paseo's own package did. `compare/record.mjs` records it.

use std::collections::HashMap;

use paseo_highlight::{
    Appearance, Highlighting, Language, MAX_SOURCE_BYTES, Step, Style, Styles, Theme,
};
use paseo_highlight::{highlight, highlight_unless};
use serde_json::{Value, json};

fn recorded(text: &str) -> Value {
    serde_json::from_str(text).expect("a recording is JSON")
}

#[test]
fn themes_have_the_same_names_and_colors() {
    let themes: Vec<Value> = Theme::ALL
        .into_iter()
        .map(|theme| {
            let colors = |appearance| -> Value {
                let colors = theme.colors(appearance);
                Style::ALL
                    .into_iter()
                    .map(|style| (style.name().to_owned(), json!(colors.of(style).to_string())))
                    .collect::<serde_json::Map<_, _>>()
                    .into()
            };
            assert_eq!(Theme::from_id(theme.id()), Some(theme));
            json!({
                "id": theme.id(),
                "label": theme.label(),
                "light": colors(Appearance::Light),
                "dark": colors(Appearance::Dark),
            })
        })
        .collect();
    assert_eq!(
        json!(themes),
        recorded(include_str!("original-themes.json"))
    );
    assert_eq!(Theme::from_id("github-light"), None);
}

#[test]
fn files_have_the_same_languages() {
    let original = recorded(include_str!("original-languages.json"));
    assert_eq!(
        json!(Language::extensions().collect::<Vec<_>>()),
        original["extensions"]
    );

    // The recording names each language after the first file that had it.
    let mut first_files: HashMap<Language, &str> = HashMap::new();
    for file in original["files"].as_array().expect("a list") {
        let name = file[0].as_str().expect("a name");
        let first =
            Language::of_file(name).map(|language| *first_files.entry(language).or_insert(name));
        assert_eq!(json!(first), file[1], "{name:?}");
    }
}

#[test]
fn code_without_a_language_has_the_same_lines() {
    for case in recorded(include_str!("original-plain.json"))
        .as_array()
        .expect("a list")
    {
        let code = case[0].as_str().expect("code");
        assert_eq!(lines(code, "notes.txt"), case[1], "{code:?}");
    }
}

/// The lines in the form of Paseo's messages.
fn lines(code: &str, file: &str) -> Value {
    highlight(code, file)
        .into_iter()
        .map(|line| -> Value {
            line.into_iter()
                .map(|token| json!({ "text": token.text, "style": token.styles.map(|styles| styles.to_string()) }))
                .collect()
        })
        .collect()
}

#[test]
fn several_styles_are_written_in_order_and_have_no_single_one() {
    let heading = Styles::from(Style::Heading);
    assert_eq!(heading.single(), Some(Style::Heading));
    let mark = heading.with(Style::Meta);
    assert_eq!(mark.to_string(), "heading meta");
    assert_eq!(
        mark.iter().collect::<Vec<_>>(),
        [Style::Heading, Style::Meta]
    );
    assert_eq!(mark.single(), None);
}

#[test]
fn gives_up_when_cancelled_or_too_large() {
    let largest = "x".repeat(MAX_SOURCE_BYTES);
    assert!(highlight_unless(&largest, "notes.txt", || false).is_some());
    assert!(highlight_unless(&format!("{largest}x"), "notes.txt", || false).is_none());
    assert!(highlight_unless("x", "notes.txt", || true).is_none());
}

#[test]
fn steps_end_with_the_same_lines() {
    let code = "one\ntwo";
    let mut work = Highlighting::new(code, None);
    let lines = loop {
        if let Step::Done(lines) = work.step() {
            break lines;
        }
    };
    assert_eq!(lines, highlight(code, "notes.txt"));
}
