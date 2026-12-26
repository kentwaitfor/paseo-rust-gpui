//! Draws the lists that the original was measured with into a folder, without opening a window.
//!
//!   cargo run -p paseo-workspaces-view --example list-pictures -- <folder>

#[path = "../tests/sample/mod.rs"]
#[allow(dead_code, reason = "the tests use the rest")]
mod sample;

use std::path::PathBuf;

use paseo_ui::driver::picture;
use paseo_ui::theme::{Preference, ThemeName};
use sample::{measured, shell};

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    // There is no mouse here.
    let is_still = |look: &&sample::Look| look.press.is_empty() && look.hover.is_none();
    for look in measured().looks.iter().filter(is_still) {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let file = folder.join(format!("{}-{theme:?}.png", look.name).to_lowercase());
            let open = shell(look, sample::Handle::default());
            let is_phone = look.is_phone();
            picture(
                &file,
                look.size(),
                Preference::Always(theme),
                |window, cx| {
                    let mut shell = open(window, cx);
                    if is_phone {
                        shell.toggle_sidebar(window, cx);
                    }
                    shell
                },
            );
        }
    }
}
