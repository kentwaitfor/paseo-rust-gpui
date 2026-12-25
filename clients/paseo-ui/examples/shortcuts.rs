//! Draws the dialog that lists the keyboard shortcuts into a folder, without opening a window.
//!
//!   cargo run -p paseo-ui --features driver --example shortcuts -- <folder>
//!
//! `compare/shortcuts-pictures.ts` saves the original's with the same names.

use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{Context, Window, px, size};
use paseo_shortcuts::{Changes, Platform, Shortcuts};
use paseo_ui::driver::picture;
use paseo_ui::sheet::Filling;
use paseo_ui::shell::Shell;
use paseo_ui::shortcuts::{DIALOG, ShortcutsDialog};
use paseo_ui::theme::{Preference, ThemeName};

/// As in the browser that the original's pictures are from.
const PLATFORM: Platform = Platform {
    is_mac: cfg!(target_os = "macos"),
    is_desktop: false,
};

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    for (shape, area) in [("wide", (1200., 800.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            for (name, wanted) in [
                ("all", ""),
                ("some", "pane"),
                ("keys", "ctrl"),
                ("nothing", "nothing like it"),
            ] {
                let file = folder.join(format!("{shape}-{theme:?}-{name}.png").to_lowercase());
                let shell = |window: &mut Window, cx: &mut Context<Shell>| {
                    let mut shell = Shell::new(window, cx);
                    shell.start(cx);
                    let shortcuts = cx.new(|_| Shortcuts::new(Changes::default()));
                    let dialog = cx.new(|cx| ShortcutsDialog::new(shortcuts, PLATFORM, window, cx));
                    let search = dialog.read(cx).search().expect("its search");
                    search.update(cx, |field, cx| field.set_text(wanted, window, cx));
                    shell.open_sheet(DIALOG, dialog, window, cx);
                    shell
                };
                let area = size(px(area.0), px(area.1));
                picture(&file, area, Preference::Always(theme), shell);
            }
        }
    }
}
