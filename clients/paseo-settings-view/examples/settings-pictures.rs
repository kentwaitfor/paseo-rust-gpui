//! Draws the settings that the original was measured with into a folder, without opening a window.
//!
//!   cargo run -p paseo-settings-view --example settings-pictures -- <folder>

#[path = "../tests/sample/mod.rs"]
#[allow(dead_code, reason = "the tests use the rest")]
mod sample;

use std::path::PathBuf;

use gpui::{px, size};
use paseo_ui::driver::picture;
use paseo_ui::theme::{Preference, ThemeName};
use sample::{looks, shell};

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    for look in looks() {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let file = folder.join(format!("{}-{theme:?}.png", look.name).to_lowercase());
            let size = size(px(look.size[0]), px(look.size[1]));
            picture(&file, size, Preference::Always(theme), |window, cx| {
                let (shell, app) = shell(window, cx);
                if let Some(page) = look.page() {
                    app.screen.update(cx, |screen, cx| screen.open(page, cx));
                }
                shell
            });
        }
    }
}
