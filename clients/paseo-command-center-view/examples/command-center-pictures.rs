//! Draws the command center into a folder, without opening a window.
//!
//!   cargo run -p paseo-command-center-view --example command-center-pictures -- <folder>
//!
//! `compare/command-center-pictures.ts` saves the original's with the same names.

#[path = "../tests/sample/mod.rs"]
#[allow(dead_code, reason = "the tests use the rest")]
mod sample;

use std::path::PathBuf;
use std::time::Duration;

use gpui::{px, size};
use paseo_shortcuts::Platform;
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::theme::{Preference, ThemeName};
use sample::{App, shows};

/// As the original in a browser on Linux.
const PLATFORM: Platform = Platform {
    is_mac: false,
    is_desktop: false,
};

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    for look in shows().looks {
        let keys: &str = look.keys().leak();
        let wait = Step::Wait(Duration::from_secs(1));
        let steps = [wait, Step::Press(keys), wait];
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let file = folder.join(format!("{}-{theme:?}.png", look.name).to_lowercase());
            let area = size(px(1200.), px(800.));
            let preference = Preference::Always(theme);
            picture_after(&steps, &file, area, preference, |window, cx| {
                let mut app = App::new(PLATFORM, window, cx);
                app.look(&look, window, cx);
                app
            });
        }
    }
}
