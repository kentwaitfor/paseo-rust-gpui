//! Saves pictures of the help menu, the report about the app and the screen for a failed start. No window opens.
//!
//!   cargo run -p paseo-help-view --example help-pictures -- <folder>

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Task, Window, point, px, size};
use paseo_help_view::{
    Diagnostics, FailedStart, HelpButton, HostVersion, Log, Stage, Version, names,
};
use paseo_ui::driver::{Step, picture, picture_after};
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{Menus, Shell};
use paseo_ui::storage::storage;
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
    for (wide, area) in [("wide", (1200., 800.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let area = size(px(area.0), px(area.1));
            let file = folder.join(format!("{wide}-{theme:?}-failed-start.png").to_lowercase());
            picture(&file, area, Preference::Always(theme), failed_start);
        }
    }
    let looks = [
        ("plain", Look::Plain),
        ("more", Look::More),
        ("menu", Look::Menu),
        ("collecting", Look::Collecting),
        ("report", Look::Report),
    ];
    for (wide, area) in [
        ("wide", (1200., 800.)),
        ("phone", (390., 844.)),
        // For a finger, with a narrow sidebar.
        ("tablet", (1280., 800.)),
    ] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            for (state, look) in looks {
                let file = folder.join(format!("{wide}-{theme:?}-{state}.png").to_lowercase());
                let has_sheet = matches!(look, Look::Collecting | Look::Report);
                let shell = move |window: &mut Window, cx: &mut Context<Shell>| {
                    if wide == "tablet" {
                        cx.set_global(Pointer::Finger);
                        let kept = r#"{"version":17,"state":{"sidebarWidth":200}}"#;
                        storage(cx).write("panel-state", kept);
                    }
                    let mut shell = Shell::new(window, cx);
                    shell.show_usage(wide != "tablet", cx);
                    shell.set_window_buttons(WindowButtons::Outside, cx);
                    shell.start(cx);
                    let kinds = [
                        HelpButton::in_footer,
                        HelpButton::in_full_footer,
                        HelpButton::on_phone,
                    ];
                    let [help, rest, more] = kinds.map(|new| {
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
                        rest: Some(HelpButton::rest_of_footer(&rest)),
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
                    Look::More if wide == "tablet" => steps.extend(click(125., 772.)),
                    Look::More => steps.extend(click(120., 808.)),
                    Look::Menu if wide == "tablet" => {
                        steps.extend(click(125., 772.));
                        steps.extend(click(128., 715.));
                    }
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

fn failed_start(window: &mut Window, cx: &mut Context<Shell>) -> Shell {
    let mut shell = Shell::new(window, cx);
    let log = Log {
        path: "/made/up/.paseo-rust/daemon.log".into(),
        text: "The port is taken\n".repeat(20),
    };
    let why = format!(
        "Daemon failed to start (exit 1). Logs: {}\nThe port is taken",
        log.path
    );
    let failed = cx.new(|cx| FailedStart::new(why, log, cx));
    shell.fail_start(failed.into(), cx);
    shell
}
