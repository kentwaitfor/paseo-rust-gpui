//! Draws the list for switching between workspaces into a folder, without opening a window.
//!
//!   cargo run -p paseo-workspaces-view --example switcher-pictures -- <folder>
//!
//! `compare/switcher-pictures.ts` saves the original's with the same names.

#[path = "../tests/sample/mod.rs"]
#[allow(dead_code, reason = "the tests use the rest")]
mod sample;

use std::path::PathBuf;
use std::time::Duration;

use gpui::{px, size};
use paseo_ui::driver::picture;
use paseo_ui::theme::{Preference, ThemeName};
use sample::switched::{App, switched};

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    for look in switched().looks {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let file = folder.join(format!("{}-{theme:?}.png", look.name).to_lowercase());
            let area = size(px(1200.), px(800.));
            picture(&file, area, Preference::Always(theme), |window, cx| {
                let mut app = App::new(Duration::ZERO, window, cx);
                app.show(&look, window, cx);
                app
            });
        }
    }
}
