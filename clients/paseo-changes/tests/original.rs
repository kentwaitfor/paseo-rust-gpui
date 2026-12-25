//! Random revisions that `compare/record-changes.mjs` gave to the original client.

use std::collections::HashSet;
use std::fs;
use std::sync::Arc;

use paseo_changes::{Revisions, Row, Told, Tree};
use paseo_content::changes::Kind;
use paseo_content::diff::{Body, Change, File, Hunk};
use serde_json::{Value, json};

#[test]
fn it_reads_as_the_original() {
    play_all(include_str!("original-changes.jsonl"));
}

#[test]
#[ignore = "needs new stories in the file PASEO_CHANGES"]
fn new_stories() {
    let path = std::env::var("PASEO_CHANGES").expect("PASEO_CHANGES");
    play_all(&fs::read_to_string(path).expect("stories"));
}

fn play_all(stories: &str) {
    assert!(!stories.is_empty());
    for (at, story) in stories.lines().enumerate() {
        let story: Value = serde_json::from_str(story).expect("a story");
        play_frames(at, &story["frames"]);
        play_tree(at, &story);
    }
}

fn play_frames(story: usize, frames: &Value) {
    let mut revisions = Revisions::default();
    for (at, frame) in frames.as_array().expect("frames").iter().enumerate() {
        let hex = frame["bytes"].as_str().expect("bytes");
        let bytes: Vec<_> = (0..hex.len() / 2)
            .map(|at| u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).expect("a byte"))
            .collect();
        let told = revisions.receive(&bytes);
        let error = told
            .as_ref()
            .err()
            .map_or(Value::Null, |broken| broken.to_string().into());
        assert_eq!(error, frame["error"], "story {story}, frame {at}");
        let told = told.ok().flatten().map_or(Value::Null, |told| show(&told));
        assert!(told == frame["told"], "story {story}, frame {at}");
    }
}

fn show(told: &Told) -> Value {
    let list = |files: &[Arc<File>]| files.iter().map(|file| show_file(file)).collect::<Vec<_>>();
    match told {
        Told::Expected(files) => {
            let mut files = list(files);
            for file in &mut files {
                file.as_object_mut().expect("a file").remove("hunks");
            }
            json!({ "loading": true, "files": files })
        }
        Told::Files {
            files,
            is_too_large,
        } => json!({ "loading": false, "files": list(files), "tooLarge": is_too_large }),
        Told::Failed(problem) => {
            json!({ "error": { "code": problem.code, "message": problem.message } })
        }
    }
}

fn show_file(file: &File) -> Value {
    let (status, hunks) = match &file.body {
        Body::Hunks(hunks) => ("ok", hunks.iter().map(show_hunk).collect()),
        Body::Binary => ("binary", vec![]),
        Body::TooLarge => ("too_large", vec![]),
    };
    let mut shown = json!({
        "path": file.path,
        "isNew": file.change == Change::Added,
        "isDeleted": file.change == Change::Deleted,
        "additions": file.additions,
        "deletions": file.deletions,
        "hunks": hunks,
        "status": status,
    });
    if let Some(path) = &file.old_path {
        shown["oldPath"] = path.as_str().into();
    }
    shown
}

fn show_hunk(hunk: &Hunk) -> Value {
    let lines = hunk.lines.iter().map(|line| {
        let kind = match line.kind {
            Kind::Context => "context",
            Kind::Added => "add",
            Kind::Removed => "remove",
            Kind::Header => "header",
        };
        let mut start = 0;
        let tokens = line.pieces.iter().map(|piece| {
            let text = &line.text[start..start + piece.length];
            start += piece.length;
            json!({ "text": text, "style": piece.style })
        });
        let tokens: Vec<_> = tokens.collect();
        let mut shown = json!({ "type": kind, "content": line.text });
        if !tokens.is_empty() {
            shown["tokens"] = tokens.into();
        }
        shown
    });
    json!({
        "oldStart": hunk.old.start, "oldCount": hunk.old.count,
        "newStart": hunk.new.start, "newCount": hunk.new.count,
        "lines": lines.collect::<Vec<_>>(),
    })
}

fn play_tree(at: usize, story: &Value) {
    let expected = &story["tree"];
    let files = expected["files"].as_array().expect("files").iter();
    let files: Vec<_> = files
        .map(|file| File {
            path: file[0].as_str().expect("a path").to_owned(),
            old_path: None,
            change: Change::Modified,
            additions: file[1].as_u64().expect("a number"),
            deletions: file[2].as_u64().expect("a number"),
            body: Body::Hunks(vec![]),
        })
        .collect();
    let tree = Tree::new(&files);
    let order = tree.order().into_iter().map(|at| &*files[at].path);
    assert_eq!(json!(order.collect::<Vec<_>>()), story["order"], "{at}");
    assert_eq!(json!(tree.folders()), expected["folders"], "{at}");
    let closed = expected["closed"].as_array().expect("folders").iter();
    let closed: HashSet<_> = closed
        .map(|path| path.as_str().expect("a path").to_owned())
        .collect();
    let rows = tree.rows(&closed).into_iter().map(|row| match row {
        Row::Folder {
            path,
            name,
            depth,
            additions,
            deletions,
        } => json!({
            "kind": "folder", "dirPath": path, "displayName": name, "depth": depth,
            "additions": additions, "deletions": deletions,
        }),
        Row::File { index, depth } => json!({ "index": index, "depth": depth }),
    });
    assert_eq!(json!(rows.collect::<Vec<_>>()), expected["rows"], "{at}");
}
