//! Draws chats into a folder, wide and narrow, light and dark, without opening a window.
//!
//!   cargo run -p paseo-chat-view --example chat-pictures -- <folder>

#[path = "../tests/sample/mod.rs"]
#[allow(dead_code, reason = "the tests use the rest")]
mod sample;

use std::path::PathBuf;
use std::time::Duration;

use gpui::{px, size};
use paseo_chat_view::{ChatView, Feed};
use paseo_client::chat::ToolStatus;
use paseo_ui::driver::picture;
use paseo_ui::theme::{Preference, ThemeName};
use sample::{
    album, at, attached, call, feed, file, notes, own_picture, prompt, read, reply, shell, thought,
    turns, working,
};
use serde_json::json;

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    let long = "Look at every line of this list, and say what is wrong with it.\n".repeat(20);
    let mut rows = turns(1..3);
    rows.extend([
        prompt(6, 3, &long),
        reply(7, 3, "Nothing is wrong with it."),
    ]);
    let code = "fn main() {\n\tprintln!(\"Hello\");\n}";
    let mut calls = turns(1..2);
    calls.extend([
        prompt(4, 2, "Look around."),
        thought(5, 2, "Where do I start? With the folder, of course."),
        reply(6, 2, "I look at the folder first."),
        shell(7, 2, "ls -l", "Cargo.toml\nsrc"),
        reply(8, 2, "And then at a file."),
        read(9, 2, "/work/src/main.rs", code),
        reply(10, 2, "Now I change it, and look at the result."),
        call(
            11,
            2,
            "Edit",
            ToolStatus::Completed,
            json!({ "type": "edit", "filePath": "/work/src/main.rs", "oldString": "Hello", "newString": "Hello you" }),
        ),
        shell(12, 2, "cargo run", "Hello you"),
        reply(13, 2, "It works, and I test it."),
        call(
            14,
            2,
            "Bash",
            ToolStatus::Running,
            json!({ "type": "shell", "command": "cargo test --workspace --all-targets" }),
        ),
    ]);
    let all_notes = [turns(1..2), notes(4, 2)].concat();
    let calls = working(feed(calls), 2, Duration::from_secs(5));
    let files = [
        file("notes.csv"),
        file("a/very/long/path/to/a/file/with/a/long/name/main.rs"),
    ];
    let many = ["plan.md", "data.csv", "more.csv", "rules.txt", "last.pdf"].map(file);
    let attachments = vec![
        attached(1, 1, "What is this?", &[own_picture("shot")], &[]),
        attached(
            2,
            2,
            "",
            &[own_picture("one"), own_picture("two")],
            &files[..1],
        ),
        attached(3, 3, "Read these.", &[own_picture("three")], &many),
        attached(4, 4, "And this", &[], &files[1..]),
    ];
    let chats: [(&str, Feed); 7] = [
        ("attachments", feed(attachments)),
        ("calls", calls.clone()),
        ("open", calls),
        ("notes", feed(all_notes)),
        ("empty", feed(vec![])),
        ("messages", feed(rows)),
        (
            "working",
            working(feed(turns(1..9)), 8, Duration::from_secs(5)),
        ),
    ];
    for (wide, area) in [("wide", (900., 800.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            for (name, feed) in &chats {
                let file = folder.join(format!("{wide}-{theme:?}-{name}.png").to_lowercase());
                let area = size(px(area.0), px(area.1));
                picture(&file, area, Preference::Always(theme), |_, cx| {
                    let mut chat = ChatView::new(feed.clone(), album(cx), |_| at(137_000), cx);
                    for id in opened(name) {
                        chat.open(id, cx);
                    }
                    chat
                });
            }
        }
    }
}

/// The rows that are open in a picture.
fn opened(chat: &str) -> &'static [&'static str] {
    match chat {
        "open" => &["row-5", "row-7", "row-9", "row-11"],
        "notes" => &["row-4", "row-10"],
        _ => &[],
    }
}
