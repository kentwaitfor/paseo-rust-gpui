//! Undoes and selects again after random keys, and compares that with CodeMirror. `compare/history-original.mjs` recorded
//! what that does.

use std::sync::Arc;
use std::time::Duration;

use paseo_content::source::Text;
use paseo_content::source::buffer::{Buffer, Change, Edit, Kind, Selection, Way};
use serde_json::{Value, json};

/// Tells what the key is.
fn press(buffer: &mut Buffer, step: &[Value], place: impl Fn(&Value) -> usize) {
    let now = Duration::from_millis(step[0].as_u64().expect("a time"));
    let range = buffer.selection().range();
    match step[1].as_str().expect("a name") {
        "undo" => {
            buffer.undo();
        }
        "redo" => {
            buffer.redo();
        }
        "undoSelection" => {
            buffer.undo_selection();
        }
        "redoSelection" => {
            buffer.redo_selection();
        }
        "select" => {
            let way = match step[2].as_str().expect("a way") {
                "keys" => Way::Keys,
                "mouse" => Way::Mouse,
                "search" => Way::Search,
                _ => Way::Other,
            };
            let [anchor, head] = [&step[3], &step[4]].map(place);
            buffer.select_by(way, Selection { anchor, head }, now);
        }
        "erase" => {
            let start = if range.is_empty() {
                range.start.saturating_sub(1)
            } else {
                range.start
            };
            let edit = Edit {
                changes: vec![Change::new(start..range.end, "")],
                selection: Selection::at(start),
                kind: Kind::Typing,
            };
            buffer.edit(edit, now);
        }
        name => {
            let kind = if name == "type" {
                Kind::Typing
            } else {
                Kind::Other
            };
            buffer.write(None, step[2].as_str().expect("a text"), kind, now);
        }
    }
}

#[test]
fn what_was_selected_is_undone_as_in_the_original() {
    let mut count = 0;
    for line in include_str!("original-history.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let mut whole = case[0].as_str().unwrap().to_owned();
        let text = Arc::new(Text::new(whole.clone().into()));
        let mut buffer = Buffer::new(text);
        let mut done = vec![];
        for step in case[1].as_array().unwrap() {
            let step = step.as_array().unwrap();
            let (wanted, step) = step.split_last().unwrap();
            done.push(json!(step).to_string());
            // It only has letters of one byte.
            press(&mut buffer, step, |at| {
                usize::try_from(at.as_u64().unwrap()).unwrap()
            });
            if let Some(text) = wanted[2].as_str() {
                text.clone_into(&mut whole);
            }
            let Selection { anchor, head } = buffer.selection();
            let last = &done[done.len().saturating_sub(12)..];
            assert_eq!(
                (buffer.text().whole(), json!([anchor, head])),
                (&*whole, json!([wanted[0], wanted[1]])),
                "after {}",
                last.join("\n")
            );
            count += 1;
        }
    }
    assert!(count > 9000, "{count} steps");
}
