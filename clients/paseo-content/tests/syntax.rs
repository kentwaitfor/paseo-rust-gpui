//! Writes code with the languages of `paseo-highlight`, and compares it with CodeMirror. `compare/syntax-original.mjs`
//! recorded what that does.

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use paseo_content::source::Text;
use paseo_content::source::buffer::{Buffer, Kind, Selection};
use paseo_content::source::commands;
use paseo_highlight::{Break, Language, Part};
use serde_json::{Value, json};

mod coding;

/// JavaScript counts in UTF-16.
fn units(text: &str, at: usize) -> usize {
    text[..at].encode_utf16().count()
}

fn place(text: &str, units: &Value) -> usize {
    let mut left = units.as_u64().unwrap();
    let mut letters = text.char_indices();
    loop {
        match letters.next() {
            Some((at, _)) if left == 0 => return at,
            Some((_, letter)) => left -= letter.len_utf16() as u64,
            None => return text.len(),
        }
    }
}

/// The text and the caret after what the original changed.
fn changed(text: &str, change: &Value) -> Value {
    let mut after = text.to_owned();
    for change in change[0].as_array().unwrap().iter().rev() {
        let range = place(text, &change[0])..place(text, &change[1]);
        after.replace_range(range, change[2].as_str().unwrap());
    }
    json!([after, change[1]])
}

fn seen(buffer: &Buffer) -> Value {
    let text = buffer.text().whole();
    json!([text, units(text, buffer.selection().head)])
}

#[test]
fn code_is_written_as_in_the_original() {
    let mut wrong = vec![];
    for line in include_str!("original-syntax.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let (file, whole) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
        let language = Language::of_file(file);
        let text = Arc::new(Text::new(whole.into()));
        let caret = place(whole, &case[2]);
        let syntax = coding::syntax(&text, language);
        let mut differs = |what: &str, own: Value, original: Value| {
            if own != original {
                wrong.push(format!(
                    "{what} in {file} at {}:\n{whole}\nnot {own}\nbut {original}",
                    case[2]
                ));
            }
        };

        let marks = syntax.brackets(caret).map_or(vec![], |found| {
            let mut ranges = vec![found.near];
            ranges.extend(found.other);
            ranges.sort_by_key(|range| range.start);
            let marks = ranges.into_iter().map(|range| {
                json!([
                    units(whole, range.start),
                    units(whole, range.end),
                    found.is_pair
                ])
            });
            marks.collect()
        });
        differs("marked", json!(marks), case[3].clone());

        let range =
            |range: Range<usize>| json!([units(whole, range.start), units(whole, range.end)]);
        let part = match syntax.part(caret) {
            Part::Comment => Some("comment"),
            Part::Text => Some("string"),
            Part::Other => None,
        };
        let element = syntax.element(caret);
        let asked = json!([
            part,
            syntax.beyond_bracket(caret, false).map(range),
            syntax.beyond_bracket(caret, true).map(range),
            element.map(|element| [range(element.open), range(element.close)]),
        ]);
        differs("asked", asked, case[6].clone());

        if case[4].is_null() {
            continue;
        }
        let mut buffer = Buffer::new(text.clone());
        buffer.select(Selection::at(caret));
        let edit = coding::break_line(&text, buffer.selection(), &syntax);
        buffer.edit(edit, Duration::ZERO);
        differs("broken", seen(&buffer), changed(whole, &case[4]));

        let mut buffer = Buffer::new(text.clone());
        buffer.select(Selection {
            anchor: caret,
            head: place(whole, &case[7][0]),
        });
        let original = if case[7][1].is_null() {
            seen(&buffer)
        } else {
            changed(whole, &case[7][1])
        };
        let edit = commands::indent_lines(&text, buffer.selection(), |place| {
            coding::indent(&syntax, place, Break::None)
        });
        if let Some(edit) = edit {
            buffer.edit(edit, Duration::ZERO);
        }
        differs("indented", seen(&buffer), original);

        let mut buffer = Buffer::new(text.clone());
        buffer.select(Selection::at(caret));
        let letter = case[5][0].as_str().unwrap();
        buffer.write(None, letter, Kind::Typing, Duration::ZERO);
        let text = buffer.text().clone();
        let line = text.range(text.line_at(caret)).start;
        let before = &text.whole()[line..buffer.selection().head];
        if language.is_some_and(|language| language.indents_anew(before)) {
            let indent = coding::indent(&coding::syntax(&text, language), line, Break::None);
            let edit = commands::indent_anew(&text, buffer.selection(), indent.unwrap());
            if let Some(edit) = edit {
                buffer.edit(edit, Duration::ZERO);
            }
        }
        let original = if case[5][1].is_null() {
            let mut typed = whole.to_owned();
            typed.insert_str(caret, letter);
            json!([typed, units(whole, caret) + 1])
        } else {
            changed(whole, &case[5][1])
        };
        differs("typed", seen(&buffer), original);
    }
    wrong.sort_by_key(String::len);
    let shown = wrong.iter().take(8).cloned().collect::<Vec<_>>();
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), shown.join("\n\n"));
}
