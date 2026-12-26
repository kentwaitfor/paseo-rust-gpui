//! Makes comments with the languages of `paseo-highlight`, and compares them with CodeMirror's.
//! `compare/comments-original.mjs` recorded what that does.

use std::sync::Arc;
use std::time::Duration;

use paseo_content::source::Text;
use paseo_content::source::buffer::{Buffer, Selection};
use paseo_content::source::comments::{self, Comments};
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

fn press(buffer: &mut Buffer, language: Option<Language>, key: &str) -> bool {
    let (text, selection) = (buffer.text().clone(), buffer.selection());
    let syntax = Syntax::read_unless(text.whole(), language, || false).expect("nobody cancels it");
    let at = |place| {
        let own = syntax.comments(place, selection.head);
        Comments {
            line: own.line,
            block: own.block,
        }
    };
    let edit = match key {
        "lines" => comments::toggle_lines(&text, selection, at),
        "block" => comments::toggle_block(&text, selection, at),
        other => panic!("no key is called {other}"),
    };
    let does = edit.is_some();
    if let Some(edit) = edit {
        buffer.edit(edit, Duration::ZERO);
    }
    does
}

#[test]
fn comments_are_made_as_in_the_original() {
    let mut wrong = vec![];
    for line in include_str!("original-comments.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let (file, whole) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
        let key = case[4].as_str().unwrap();
        let mut buffer = Buffer::new(Arc::new(Text::new(whole.into())));
        buffer.select(Selection {
            anchor: place(whole, &case[2]),
            head: place(whole, &case[3]),
        });
        let mut seen = vec![];
        let mut wanted = vec![];
        for step in case[5].as_array().unwrap() {
            let end = whole.encode_utf16().count() as u64 - step[1].as_u64().unwrap();
            let range = place(whole, &step[0])..place(whole, &json!(end));
            let mut after = whole.to_owned();
            after.replace_range(range, step[2].as_str().unwrap());
            wanted.push(json!([after, step[3], step[4]]));
        }
        while seen.len() < 3 && press(&mut buffer, Language::of_file(file), key) {
            let (text, selection) = (buffer.text().whole(), buffer.selection());
            let [anchor, head] =
                [selection.anchor, selection.head].map(|at| text[..at].encode_utf16().count());
            seen.push(json!([text, anchor, head]));
        }
        if seen != wanted {
            let (seen, wanted) = (json!(seen), json!(wanted));
            wrong.push(format!(
                "{key} in {file} from {} to {}:\n{whole}\nnot {seen}\nbut {wanted}",
                case[2], case[3]
            ));
        }
    }
    wrong.sort_by_key(String::len);
    let shown = wrong.iter().take(8).cloned().collect::<Vec<_>>();
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), shown.join("\n\n"));
}
