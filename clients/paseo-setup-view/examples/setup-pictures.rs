//! Saves pictures of the first setup. No window opens.
//!
//!   cargo run -p paseo-setup-view --example setup-pictures -- <folder>

use std::path::PathBuf;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Empty, Window, px, size};
use paseo_settings::Device;
use paseo_settings_view::Choices;
use paseo_setup::Step;
use paseo_setup_view::{FirstSetup, names};
use paseo_ui::driver::picture;
use paseo_ui::shell::Shell;
use paseo_ui::storage::Memory;
use paseo_ui::theme::{Preference, ThemeName};

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    let looks = [
        ("appearance", Step::Appearance, false),
        ("projects", Step::Projects, false),
        ("projects-added", Step::Projects, true),
        ("orchestration", Step::Orchestration, false),
    ];
    for (wide, area) in [("wide", (1200., 800.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            for (state, step, has_projects) in looks {
                let file = folder.join(format!("{wide}-{theme:?}-{state}.png").to_lowercase());
                let area = size(px(area.0), px(area.1));
                let shell = move |window: &mut Window, cx: &mut Context<Shell>| {
                    let mut shell = Shell::new(window, cx);
                    shell.start(cx);
                    let choices =
                        cx.new(|_| Choices::load(Device::Desk, Rc::new(Memory::default())));
                    let setup = cx.new(|cx| {
                        let list = cx.new(|_| Empty).into();
                        let mut own = FirstSetup::new(false, choices, list);
                        own.reopen(cx);
                        own.go_to(step, cx);
                        if has_projects {
                            own.set_projects(vec!["/work/shop".into(), "/work/notes".into()], cx);
                        }
                        own
                    });
                    shell.open_sheet(names::SETUP, setup, window, cx);
                    shell
                };
                picture(&file, area, Preference::Always(theme), shell);
            }
        }
    }
}
