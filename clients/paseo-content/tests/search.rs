//! Looks for texts in a text as CodeMirror does.

use std::sync::Arc;
use std::time::Duration;

use paseo_content::source::Text;
use paseo_content::source::buffer::{Buffer, Edit, Kind, Selection};
use paseo_content::source::search::{Query, find_next, find_previous, replace_all, replace_next};
use serde_json::{Value, json};

fn found(text: &str, search: &str) -> Vec<String> {
    let text = Text::new(text.into());
    Query::new(search, "")
        .matches(&text, 0..text.whole().len())
        .map(|found| text.whole()[found.range].to_owned())
        .collect()
}

#[test]
fn capitals_and_accents_do_not_matter() {
    assert_eq!(found("One one ONE", "oNe"), ["One", "one", "ONE"]);
    assert_eq!(found("café cafe\u{301}", "CAFÉ"), ["café", "cafe\u{301}"]);
    assert_eq!(found("aaaaa", "aa"), ["aa", "aa"]);
    assert_eq!(found("one", ""), [""; 0]);
    // It's in a letter, and so it is not replaced.
    assert_eq!(found("é", "e"), ["é"]);
    let text = Text::new("é".into());
    let all = replace_all(&Query::new("e", "x"), &text, Selection::at(0));
    assert_eq!(all, None);
}

#[test]
fn looking_back_goes_through_long_texts() {
    let text = format!("one{}", " two".repeat(20_000));
    let text = Text::new(text.into());
    let end = Selection::at(text.whole().len());
    let one = find_previous(&Query::new("one", ""), &text, end);
    assert_eq!(one, Some(Selection { anchor: 0, head: 3 }));
}

/// `compare/search-original.mjs` did the same in CodeMirror.
#[test]
fn it_finds_and_replaces_as_the_original() {
    let mut wrong = vec![];
    for line in include_str!("original-search.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let word = |at: usize| case[at].as_str().unwrap();
        let (whole, query) = (word(0), Query::new(word(1), word(2)));
        // JavaScript counts in UTF-16.
        let units = |text: &str, at: usize| text[..at].encode_utf16().count();
        let place = |value: &Value| {
            let wanted = value.as_u64().unwrap() as usize;
            let mut places = whole.char_indices().map(|(at, _)| at);
            places
                .find(|at| units(whole, *at) == wanted)
                .unwrap_or(whole.len())
        };
        let text = Text::new(whole.into());
        let matches: Vec<_> = query
            .matches(&text, 0..whole.len())
            .map(|found| {
                let places = [found.range.start, found.range.end].map(|at| units(whole, at));
                json!([places[0], places[1], found.is_precise])
            })
            .collect();
        let selection = Selection {
            anchor: place(&case[4]),
            head: place(&case[5]),
        };
        let goes = |selection: Option<Selection>| {
            selection.map(|selection| Edit {
                changes: vec![],
                selection,
                kind: Kind::Other,
            })
        };
        let edit = match word(6) {
            "next" => goes(find_next(&query, &text, selection)),
            "previous" => goes(find_previous(&query, &text, selection)),
            "replace" => replace_next(&query, &text, selection),
            "replaceAll" => replace_all(&query, &text, selection),
            other => panic!("nothing is called {other}"),
        };
        let after = edit.map(|edit| {
            let mut buffer = Buffer::new(Arc::new(text));
            buffer.select(selection);
            buffer.edit(edit, Duration::ZERO);
            let (after, at) = (buffer.text().whole(), buffer.selection());
            json!([after, units(after, at.anchor), units(after, at.head)])
        });
        let after = after.unwrap_or(Value::Null);
        if json!(matches) != case[3] || after != case[7] {
            wrong.push(format!("{line} not {matches:?} {after}"));
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}
