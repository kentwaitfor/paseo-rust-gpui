//! Compares with what Paseo's own package did. `compare/record.mjs` records it.

use std::collections::HashMap;

use paseo_highlight::{
    Appearance, Highlighting, Language, Line, MAX_SOURCE_BYTES, Step, Style, Styles, Theme,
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
    // Of the app's settings, not of its list of themes.
    assert_eq!(Theme::default().id(), "one");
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

/// The lines in the short form of the recorded colors.
fn compact(lines: &[Line]) -> Value {
    lines
        .iter()
        .map(|line| {
            line.iter()
                .map(|token| {
                    json!([
                        token.text,
                        token.styles.as_ref().map(|styles| styles.to_string())
                    ])
                })
                .collect::<Value>()
        })
        .collect()
}

/// FNV-1a, as in `compare/record.mjs`.
fn hash(value: &Value) -> String {
    let hash = value
        .to_string()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash: u64, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("{hash:x}")
}

#[test]
fn code_has_the_same_colors() {
    let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples");
    let recorded = recorded(include_str!("original-colors.json"));
    for case in recorded.as_array().expect("a list") {
        let file = case["file"].as_str().expect("a name");
        let code = std::fs::read_to_string(samples.join(file)).expect("a sample");
        let lines = compact(&highlight(&code, file));
        let (lines, original) = (lines.as_array(), case["lines"].as_array());
        let (lines, original) = (lines.expect("lines"), original.expect("lines"));
        for (index, (line, original)) in lines.iter().zip(original).enumerate() {
            assert_eq!(line, original, "{file}, line {}", index + 1);
        }
        assert_eq!(lines.len(), original.len(), "{file}");

        let mut work = Highlighting::new(&code, Language::of_file(file)).first_lines(3);
        let first = loop {
            match work.step() {
                Step::Working => {}
                Step::FirstLines(lines) | Step::Done(lines) => break lines,
            }
        };
        assert_eq!(
            hash(&compact(&first)),
            case["firstLines"],
            "the first lines of {file}"
        );

        for (index, broken) in case["broken"]
            .as_array()
            .expect("a list")
            .iter()
            .enumerate()
        {
            let code = broken[1].as_str().expect("code");
            let lines = compact(&highlight(code, file));
            assert_eq!(
                hash(&lines),
                broken[0],
                "broken code {index} of {file}: {lines}"
            );
        }
    }
}

#[test]
fn long_and_deeply_nested_code_has_the_same_colors() {
    let recorded = recorded(include_str!("original-long.json"));
    for case in recorded.as_array().expect("a list") {
        let text = |index: usize| case[index].as_str().expect("a text");
        let count = case[3].as_u64().expect("a number") as usize;
        let code = [text(1), &text(2).repeat(count), text(4)].concat();
        let colors = hash(&compact(&highlight(&code, text(0))));
        assert_eq!(colors, case[5], "{} times {:?}", count, text(2));
    }
}

#[test]
fn deeply_nested_code_needs_little_memory_on_the_stack() {
    let work = || {
        for (file, piece) in [
            ("a.js", "[("),
            ("a.py", "(["),
            ("a.json", "[{\"a\":"),
            ("a.xml", "<a>"),
            ("a.yaml", "[{a: "),
            ("a.yaml", "- "),
            ("a.rs", "{("),
            ("a.cs", "$\"{"),
            ("a.nix", "\"${"),
            ("a.tf", "\"${"),
            ("a.ex", "\"#{"),
            ("a.html", "<b>"),
            ("a.svelte", "{#if a}"),
            ("a.astro", "{`${"),
            ("a.vue", "{{["),
            ("a.md", "> "),
            ("a.md", "- "),
            ("a.md", "*a **b "),
            ("a.md", "_a_ ["),
        ] {
            highlight(&piece.repeat(5000), file);
        }
    };
    let thread = std::thread::Builder::new().stack_size(256 * 1024);
    thread
        .spawn(work)
        .expect("a thread")
        .join()
        .expect("colors");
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
