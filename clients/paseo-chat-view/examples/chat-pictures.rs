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
use paseo_ui::driver::picture;
use paseo_ui::theme::{Preference, ThemeName};
use sample::{at, feed, prompt, reply, turns, working};

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    let long = "Look at every line of this list, and say what is wrong with it.\n".repeat(20);
    let mut rows = turns(1..3);
    rows.extend([
        prompt(6, 3, &long),
        reply(7, 3, "Nothing is wrong with it."),
    ]);
    let chats: [(&str, Feed); 3] = [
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
                    ChatView::new(feed.clone(), |_| at(137_000), cx)
                });
            }
        }
    }
}
