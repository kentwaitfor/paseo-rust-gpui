//! Draws the settings that the original was measured with into a folder, without opening a window.
//!
//!   cargo run -p paseo-settings-view --example settings-pictures -- <folder>

#[path = "../tests/sample/mod.rs"]
#[allow(dead_code, reason = "the tests use the rest")]
mod sample;

use std::path::PathBuf;
use std::time::Duration;

use gpui::{point, px, size};
use paseo_settings_view::{AppPage, Page};
use paseo_ui::driver::{Step, picture, picture_after};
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
    // The original was not measured with these.
    for (kind, window) in [("wide", (1200., 900.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let window = size(px(window.0), px(window.1));
            for page in ["hosts", "host"] {
                let file = folder.join(format!("{page}-{kind}-{theme:?}.png").to_lowercase());
                let theme = Preference::Always(theme);
                let open = |window: &mut gpui::Window, cx: &mut gpui::Context<_>| {
                    let (shell, app) = shell(window, cx);
                    let page = Page::App(AppPage::Hosts);
                    app.screen.update(cx, |screen, cx| screen.open(page, cx));
                    shell
                };
                let wait = || Step::Wait(Duration::from_secs(1));
                // On the first host.
                let host = point(window.width / 2., px(170.));
                let steps = match page {
                    "host" => vec![wait(), Step::Click(host, 1), wait()],
                    _ => vec![wait()],
                };
                picture_after(&steps, &file, window, theme, open);
            }
        }
    }
}
