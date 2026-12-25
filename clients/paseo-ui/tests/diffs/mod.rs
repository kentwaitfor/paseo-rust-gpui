//! The changed files that `compare/diff-pictures.ts` made, as the original's daemon tells them.

use std::sync::Arc;

use paseo_content::changes::Kind;
use paseo_content::diff::{Body, Change, File, Hunk, Line, Piece, Span};
use serde_json::Value;

pub fn files() -> Vec<Arc<File>> {
    let files: Vec<Value> = serde_json::from_str(include_str!("files.json")).expect("files");
    files.iter().map(|value| Arc::new(file(value))).collect()
}

fn text(value: &Value) -> String {
    value.as_str().expect("a text").to_owned()
}

fn list<T>(value: &Value, read: fn(&Value) -> T) -> Vec<T> {
    value.as_array().into_iter().flatten().map(read).collect()
}

fn file(value: &Value) -> File {
    let count = |name: &str| value[name].as_u64().expect("a number");
    File {
        path: text(&value["path"]),
        old_path: value["oldPath"].as_str().map(String::from),
        change: match (&value["isNew"], &value["isDeleted"]) {
            (Value::Bool(true), _) => Change::Added,
            (_, Value::Bool(true)) => Change::Deleted,
            _ => Change::Modified,
        },
        additions: count("additions"),
        deletions: count("deletions"),
        body: match value["status"].as_str() {
            Some("binary") => Body::Binary,
            Some("too_large") => Body::TooLarge,
            _ => Body::Hunks(list(&value["hunks"], hunk)),
        },
    }
}

fn hunk(value: &Value) -> Hunk {
    let span = |start: &str, count: &str| {
        let number = |name| value[name].as_u64().expect("a number");
        Span {
            start: number(start),
            count: number(count),
        }
    };
    Hunk {
        old: span("oldStart", "oldCount"),
        new: span("newStart", "newCount"),
        lines: list(&value["lines"], |line| Line {
            kind: match line["type"].as_str() {
                Some("add") => Kind::Added,
                Some("remove") => Kind::Removed,
                Some("context") => Kind::Context,
                _ => Kind::Header,
            },
            text: text(&line["content"]),
            pieces: list(&line["tokens"], |piece| Piece {
                length: text(&piece["text"]).len(),
                style: piece["style"].as_str().map(String::from),
            }),
        }),
    }
}
