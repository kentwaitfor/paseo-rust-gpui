//! Moves and selects by the parts of the code, and compares that with CodeMirror. `compare/moving-original.mjs` recorded
//! what that does.

use std::sync::Arc;

use paseo_content::source::Text;
use paseo_content::source::buffer::{Buffer, Selection};
use paseo_content::source::commands;
use paseo_highlight::{Language, Syntax};
use serde_json::{Value, json};

/// The place in bytes of one in UTF-16, in which JavaScript counts.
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

fn press(buffer: &mut Buffer, language: Option<Language>, key: &str) {
    let (text, selection) = (buffer.text().clone(), buffer.selection());
    let syntax = Syntax::read_unless(text.whole(), language, || false).expect("nobody cancels it");
    let head = selection.head;
    let to = match key {
        "back" | "ahead" => Some(Selection::at(syntax.beyond_part(head, key == "ahead"))),
        "bracket" => syntax.across_brackets(head).map(Selection::at),
        "around" => syntax.around(selection.range()).map(|part| Selection {
            anchor: part.end,
            head: part.start,
        }),
        "word" if selection.is_empty() => Some(commands::word(&text, head)),
        "word" => None,
        other => panic!("no key is called {other}"),
    };
    if let Some(to) = to {
        buffer.select(to);
    }
}

#[test]
fn keys_know_the_parts_of_the_code_as_in_the_original() {
    let mut wrong = vec![];
    for line in include_str!("original-moving.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let (file, whole) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
        let key = case[4].as_str().unwrap();
        let mut buffer = Buffer::new(Arc::new(Text::new(whole.into())));
        buffer.select(Selection {
            anchor: place(whole, &case[2]),
            head: place(whole, &case[3]),
        });
        let mut wanted = json!([case[2], case[3]]);
        for time in 0..4 {
            // Without a step, the key did nothing.
            if let Some(step) = case[5].get(time) {
                wanted = step.clone();
            }
            press(&mut buffer, Language::of_file(file), key);
            let selection = buffer.selection();
            let [anchor, head] =
                [selection.anchor, selection.head].map(|at| whole[..at].encode_utf16().count());
            let seen = json!([anchor, head]);
            if seen != wanted {
                wrong.push(format!(
                    "{key} in {file} from {} to {}, time {time}:\n{whole}\nnot {seen}\nbut {wanted}",
                    case[2], case[3]
                ));
                break;
            }
        }
    }
    wrong.sort_by_key(String::len);
    let shown = wrong.iter().take(8).cloned().collect::<Vec<_>>();
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), shown.join("\n\n"));
}
