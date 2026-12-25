//! Saves pictures of the form for a direct connection. No window opens.
//!
//!   cargo run -p paseo-hosts-view --example add-host-pictures -- <folder>

use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{Context, Window, px, size};
use paseo_hosts_view::{AddHost, names};
use paseo_ui::driver::picture;
use paseo_ui::shell::Shell;
use paseo_ui::theme::{Preference, ThemeName};

const FAILURE: &str = "We failed to connect to tcp://127.0.0.1:1.
Unable to connect. Check the host/port and that the daemon is reachable.
Details: Transport closed (code 0)";

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    for (wide, area) in [("wide", (1200., 800.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let take = |state: &str, change: fn(&mut AddHost, &mut Context<AddHost>)| {
                let file = folder.join(format!("{wide}-{theme:?}-{state}.png").to_lowercase());
                let area = size(px(area.0), px(area.1));
                let shell = |window: &mut Window, cx: &mut Context<Shell>| {
                    let mut shell = Shell::new(window, cx);
                    shell.welcome(cx);
                    let form = cx.new(|cx| AddHost::new(window, cx));
                    form.update(cx, change);
                    shell.open_sheet(names::ADD_HOST, form, window, cx);
                    shell
                };
                picture(&file, area, Preference::Always(theme), shell);
            };
            take("form", |_, _| {});
            take("error", |form, cx| form.fail(FAILURE, cx));
        }
    }
}
