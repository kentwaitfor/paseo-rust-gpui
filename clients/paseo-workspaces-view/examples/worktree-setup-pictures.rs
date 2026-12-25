//! Draws the panel as `compare/worktree-setup-pictures.ts` shows it in the original, with the setups that it wrote
//! down, without opening a window.
//!
//!   cargo run -p paseo-workspaces-view --example worktree-setup-pictures -- <folder> [part of a name]

use std::path::PathBuf;
use std::time::Duration;
use std::{env, fs};

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, point, px, size};
use paseo_protocol::WorkspaceSetupSnapshot;
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::font;
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};
use paseo_workspaces::worktree_setup::WorktreeSetup;
use paseo_workspaces_view::{Observed, SetupPanel};
use serde_json::{Map, Value};

/// The panel where the original has it: beside the sidebar, below the tabs.
struct Page(Entity<SetupPanel>);

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_phone = window.viewport_size().width < px(400.);
        let (left, top) = if is_phone { (0., 64.) } else { (320., 72.) };
        let panel = div().absolute().right_0().bottom_0();
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .font_family("Liberation Sans")
            .child(panel.left(px(left)).top(px(top)).child(self.0.clone()))
    }
}

struct Case {
    name: String,
    shows: &'static str,
    steps: Vec<Step>,
}

fn cases(setups: &Map<String, Value>) -> Vec<Case> {
    let click = |x, y| Step::Click(point(px(x), px(y)), 1);
    let more = [
        (
            "all-open",
            "completed",
            vec![click(600., 106.), click(600., 260.)],
        ),
        ("closed", "completed", vec![click(600., 190.)]),
        ("old", "waiting", vec![]),
        ("starting", "blocked", vec![click(430., 179.)]),
        ("not-started", "blocked", vec![click(430., 179.)]),
        ("phone", "failed", vec![]),
        ("phone-blocked", "blocked", vec![]),
    ];
    let more = more.map(|(name, shows, steps)| Case {
        name: name.to_owned(),
        shows,
        steps,
    });
    let own = setups.keys().map(|name| Case {
        name: name.clone(),
        shows: "",
        steps: vec![],
    });
    own.chain(more).collect()
}

fn main() {
    let mut arguments = env::args().skip(1);
    let folder: PathBuf = arguments.next().expect("a folder").into();
    let only = arguments.next().unwrap_or_default();
    let setups = fs::read_to_string(folder.join("worktree-setups.json")).expect("setups");
    let setups: Map<String, Value> = serde_json::from_str(&setups).expect("JSON");
    for theme in [ThemeName::Light, ThemeName::Dark] {
        for case in cases(&setups) {
            if !case.name.contains(&only) {
                continue;
            }
            let file = format!("{}-{theme:?}-port.png", case.name).to_lowercase();
            let is_phone = case.name.starts_with("phone");
            let area = match is_phone {
                true => size(px(390.), px(844.)),
                false => size(px(900.), px(800.)),
            };
            let shows = if case.shows.is_empty() {
                &*case.name
            } else {
                case.shows
            };
            let told: Option<WorkspaceSetupSnapshot> =
                serde_json::from_value(setups[shows].clone()).expect("a setup");
            let observed = match &*case.name {
                "old" => Observed::Unsupported,
                _ => Observed::Said(told.as_ref().map(WorktreeSetup::from)),
            };
            let fails = case.name == "not-started";
            let away = Step::MoveTo(point(px(5.), area.height - px(5.)));
            let mut steps = case.steps;
            steps.extend([away, Step::Wait(Duration::from_secs(1))]);
            picture_after(
                &steps,
                &folder.join(file),
                area,
                Preference::Always(theme),
                |_, cx| {
                    font::choose(&["Liberation Sans".into()], &["Liberation Mono".into()], cx);
                    if is_phone {
                        cx.set_global(Pointer::Finger);
                    }
                    let panel = cx.new(SetupPanel::new);
                    panel.update(cx, |panel, cx| panel.tell(observed, true, cx));
                    if fails {
                        let why = "The setup is running already";
                        cx.subscribe(&panel, move |_, panel, _, cx| {
                            panel.update(cx, |panel, cx| panel.run_ended(Err(why.into()), cx));
                        })
                        .detach();
                    }
                    Page(panel)
                },
            );
        }
    }
}
