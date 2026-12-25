//! Draws the screens into a folder, light and dark, without opening a window.
//!
//!   cargo run -p paseo-ui --features driver --example pictures -- <folder>

use std::path::PathBuf;

use gpui::{px, size};
use paseo_ui::driver::picture;
use paseo_ui::shell::Shell;
use paseo_ui::theme::{Preference, ThemeName};

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    for (wide, area) in [("wide", (1440., 900.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let file = folder.join(format!("{wide}-{theme:?}-startup.png").to_lowercase());
            let area = size(px(area.0), px(area.1));
            picture(&file, area, Preference::Always(theme), Shell::new);
        }
    }
}
