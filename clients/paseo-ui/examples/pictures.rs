//! Draws the screens into a folder, light and dark, without opening a window.
//!
//!   cargo run -p paseo-ui --features driver --example pictures -- <folder>

use std::path::PathBuf;

use gpui::{Context, Window, px, size};
use paseo_ui::driver::picture;
use paseo_ui::shell::Shell;
use paseo_ui::theme::{Preference, ThemeName};

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    for (wide, area) in [("wide", (1200., 800.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let take = |screen: &str, view: fn(&mut Window, &mut Context<Shell>) -> Shell| {
                let file = folder.join(format!("{wide}-{theme:?}-{screen}.png").to_lowercase());
                let area = size(px(area.0), px(area.1));
                picture(&file, area, Preference::Always(theme), view);
            };
            take("startup", Shell::new);
            take("welcome", |window, cx| {
                let mut shell = Shell::new(window, cx);
                shell.welcome(cx);
                shell
            });
            take("layout", started);
            take("toggled", |window, cx| {
                let mut shell = started(window, cx);
                shell.toggle_sidebar(window, cx);
                shell
            });
        }
    }
}

fn started(window: &mut Window, cx: &mut Context<Shell>) -> Shell {
    let mut shell = Shell::new(window, cx);
    shell.start(cx);
    shell
}
