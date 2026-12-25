//! Saves pictures of the help menu and the report about the app. No window opens.
//!
//!   cargo run -p paseo-help-view --example help-pictures -- <folder>

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Task, Window, point, px, size};
use paseo_help_view::{Diagnostics, HelpButton, HostVersion, Stage, Version, names};
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::shell::{Menus, Shell};
use paseo_ui::theme::{Preference, ThemeName};
use paseo_ui::window_buttons::WindowButtons;

const WAIT: Step = Step::Wait(Duration::from_secs(1));
const REPORT: &str = include_str!("../tests/report.txt");

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Plain,
    More,
    Menu,
    Collecting,
    Report,
}

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    let looks = [
        ("plain", Look::Plain),
        ("more", Look::More),
        ("menu", Look::Menu),
        ("collecting", Look::Collecting),
        ("report", Look::Report),
    ];
    for (wide, area) in [("wide", (1200., 800.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            for (state, look) in looks {
                let file = folder.join(format!("{wide}-{theme:?}-{state}.png").to_lowercase());
                let has_sheet = matches!(look, Look::Collecting | Look::Report);
                let shell = move |window: &mut Window, cx: &mut Context<Shell>| {
                    let mut shell = Shell::new(window, cx);
                    shell.set_window_buttons(WindowButtons::Outside, cx);
                    shell.start(cx);
                    let [help, more] = [HelpButton::in_footer, HelpButton::on_phone].map(|new| {
                        cx.new(|cx| {
                            let mut button = new(cx);
                            let host = HostVersion {
                                id: "srv_parity".into(),
                                label: "box".into(),
                                version: Version::Known("0.22.4".into()),
                            };
                            button.show_hosts(vec![host], cx);
                            button
                        })
                    });
                    let menus = Menus {
                        help: Some(help.into()),
                        more: Some(more.into()),
                    };
                    shell.show_menus(menus, cx);
                    if has_sheet {
                        let sheet = cx.new(|cx| {
                            let mut sheet = Diagnostics::new(Rc::new(|_, _| Task::ready(())), cx);
                            sheet.progress("client", "Client", Stage::Done, cx);
                            sheet.progress("host", "box", Stage::Running, cx);
                            if look == Look::Report {
                                sheet.finish(REPORT.into(), cx);
                            }
                            sheet
                        });
                        shell.open_sheet(names::DIAGNOSTICS, sheet, window, cx);
                    }
                    shell
                };
                let area = size(px(area.0), px(area.1));
                let click = |x: f32, y: f32| [Step::Click(point(px(x), px(y)), 1), WAIT];
                let mut steps = vec![WAIT];
                if wide == "phone" && !has_sheet {
                    steps.extend(click(34., 36.));
                }
                match look {
                    Look::More => steps.extend(click(120., 808.)),
                    Look::Menu if wide == "phone" => {
                        steps.extend(click(120., 808.));
                        steps.extend(click(195., 813.));
                    }
                    Look::Menu => steps.extend(click(269., 780.)),
                    Look::Plain | Look::Collecting | Look::Report => {}
                }
                picture_after(&steps, &file, area, Preference::Always(theme), shell);
            }
        }
    }
}
