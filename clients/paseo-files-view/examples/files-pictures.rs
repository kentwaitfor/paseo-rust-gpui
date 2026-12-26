//! Draws the files as `compare/files-pictures.ts` shows them in the original, with what it found,
//! without opening a window.
//!
//!   cargo run -p paseo-files-view --example files-pictures -- <folder> [part of a name]

#[allow(dead_code)]
#[path = "../tests/daemon/mod.rs"]
mod daemon;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use std::{env, fs};

use daemon::Daemon;
use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, point, px, size};
use paseo_files::{Entry, Found, Kind};
use paseo_ui::driver::{self, Step, picture_after};
use paseo_ui::file_menu::{FileAction, Offers};
use paseo_ui::font;
use paseo_ui::theme::{ActiveTheme, Preference};
use serde_json::Value;

/// The pane where the original has it: in a sidebar, below its tabs.
struct Page(Entity<Daemon>);

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pane = div().absolute().right_0().bottom_0();
        let pane = if window.viewport_size().width < px(400.) {
            pane.left_0().top(px(44.))
        } else {
            pane.left(px(880.)).top(px(36.))
        };
        let pane = pane.bg(cx.theme().colors.surface_sidebar);
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .font_family(font::interface(cx))
            .child(pane.child(self.0.clone()))
    }
}

fn kind(value: &Value) -> Kind {
    match value["kind"].as_str() {
        Some("directory") => Kind::Folder,
        _ => Kind::File,
    }
}

fn text(value: &Value, name: &str) -> String {
    value[name].as_str().expect("a text").into()
}

fn read(kept: &Value) -> (HashMap<String, Vec<Entry>>, Vec<Found>) {
    let entry = |value: &Value| Entry {
        name: text(value, "name"),
        path: text(value, "path"),
        kind: kind(value),
        size: value["size"].as_u64().expect("a size"),
        modified: 0,
    };
    let list = |value: &Value| value.as_array().expect("a list").clone();
    let known = kept["known"].as_object().expect("folders");
    let known = known
        .iter()
        .map(|(path, own)| (path.clone(), list(own).iter().map(entry).collect()));
    let found = list(&kept["found"]);
    let found = found.iter().map(|value| Found {
        path: text(value, "path"),
        kind: kind(value),
    });
    (known.collect(), found.collect())
}

fn cases() -> Vec<(&'static str, Vec<Step>)> {
    let at = |x, y| point(px(x), px(y));
    let pause = Step::Wait(Duration::from_millis(300));
    let click = |x, y| Step::Click(at(x, y), 1);
    let menu = |x, y| Step::RightClick(at(x, y));
    // The folders `src` and `src/app`.
    let open = vec![click(1040., 158.), pause, click(1040., 186.), pause];
    let after = |steps: &[Step]| [&open, steps].concat();
    let phone = [click(195., 178.), pause, click(195., 206.), pause];
    let search = click(1040., 94.);
    vec![
        ("all", vec![]),
        ("open", open.clone()),
        ("hover", after(&[Step::MoveTo(at(1040., 242.))])),
        ("file", after(&[menu(1040., 242.)])),
        ("folder", after(&[menu(1040., 186.)])),
        ("area", vec![menu(980., 600.)]),
        (
            "rename",
            after(&[menu(1040., 242.), pause, click(1090., 492.)]),
        ),
        (
            "create",
            after(&[menu(1040., 186.), pause, click(1090., 208.)]),
        ),
        ("hidden", vec![click(1164., 53.5)]),
        ("found", vec![search, Step::Write("ma")]),
        (
            "found-menu",
            vec![search, Step::Write("ma"), pause, menu(1040., 130.)],
        ),
        ("nothing", vec![search, Step::Write("zzqq")]),
        ("phone", phone.to_vec()),
        ("phone-menu", [&phone[..], &[menu(195., 262.)]].concat()),
    ]
}

fn main() {
    let mut arguments = env::args().skip(1);
    let folder: PathBuf = arguments.next().expect("a folder").into();
    let only = arguments.next().unwrap_or_default();
    let kept = fs::read_to_string(folder.join("files.json")).expect("the files");
    let (disk, found) = read(&serde_json::from_str(&kept).expect("files"));
    let offers = Offers {
        actions: vec![
            FileAction::NewFile,
            FileAction::NewFolder,
            FileAction::Open,
            FileAction::OpenToSide,
            FileAction::CopyPath,
            FileAction::CopyRelativePath,
            FileAction::Download,
            FileAction::AddToChat,
            FileAction::Rename,
            FileAction::Duplicate,
            FileAction::Delete,
        ],
        ..Offers::default()
    };
    for theme in driver::themes() {
        for (case, own) in cases() {
            if !case.contains(&only) {
                continue;
            }
            let area = match case.starts_with("phone") {
                true => size(px(390.), px(844.)),
                false => size(px(1200.), px(800.)),
            };
            let mut steps = vec![Step::MoveTo(point(px(300.), px(300.)))];
            steps.extend(own);
            steps.push(Step::Wait(Duration::from_secs(1)));
            let name = format!("files-{case}-{theme:?}-port.png").to_lowercase();
            picture_after(
                &steps,
                &folder.join(name),
                area,
                Preference::Always(theme),
                |window, cx| {
                    font::choose(&["Liberation Sans".into()], &["Liberation Mono".into()], cx);
                    Page(cx.new(|cx| {
                        let mut daemon = Daemon::new(disk.clone(), offers.clone(), window, cx);
                        if case != "nothing" {
                            daemon.found.clone_from(&found);
                        }
                        daemon.connect(window, cx);
                        daemon
                    }))
                },
            );
        }
    }
}
