//! Draws the panel as `compare/pull-request-pictures.ts` shows it in the original, with the pull
//! requests that it wrote down, without opening a window.
//!
//!   cargo run -p paseo-pull-request-view --example pull-request-pictures -- <folder> [part of a name]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::{env, fs};

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, point, px, size};
use paseo_git_actions::Forge;
use paseo_pull_request::PullRequest;
use paseo_pull_request_view::{Jobs, Panel, Shown, Told};
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::font;
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};
use serde_json::Value;

const UI: &str = "Liberation Sans";

/// The panel where the original has it: in a sidebar, below its tabs.
struct Page(Entity<Panel>);

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = div().absolute().right_0().bottom_0();
        let panel = if window.viewport_size().width < px(400.) {
            panel.left_0().top(px(44.))
        } else {
            panel.left(px(880.)).top(px(36.))
        };
        let panel = panel.bg(cx.theme().colors.surface_sidebar);
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .font_family(UI)
            .child(panel.child(self.0.clone()))
    }
}

struct Case {
    name: &'static str,
    request: &'static str,
    steps: Vec<Step>,
}

/// How far the messages can be scrolled at most.
const END: f32 = 5000.;

fn cases() -> Vec<Case> {
    let at = |x, y| point(px(x), px(y));
    let case = |name, steps| Case {
        name,
        request: "open",
        steps,
    };
    let of = |name, request| Case {
        name,
        request,
        steps: vec![],
    };
    let hover = |x, y| vec![Step::MoveTo(at(x, y))];
    let click = |x, y| vec![Step::Click(at(x, y), 1)];
    let scroll = |by| Step::Scroll(at(1000., 700.), at(0., by));
    let wait = || Step::Wait(Duration::from_millis(100));
    vec![
        case("open", vec![]),
        case("header-hover", hover(1040., 110.)),
        case("view-hover", hover(918., 53.5)),
        case("checks-hover", hover(1043., 209.)),
        case("check-hover", hover(1040., 270.)),
        case("checks-closed", click(1043., 209.)),
        case("group-closed", click(920., 243.)),
        case("activity-closed", click(1000., 484.)),
        case(
            "dragged",
            vec![Step::Drag(at(980., 468.5), at(980., 228.5))],
        ),
        case("card-hover", hover(992., 595.)),
        case("card-closed", click(992., 553.)),
        case(
            "menu",
            vec![
                Step::MoveTo(at(992., 595.)),
                wait(),
                Step::Click(at(1166., 553.), 1),
            ],
        ),
        case("reviews", vec![scroll(224.)]),
        case(
            "review-closed",
            vec![Step::Click(at(1092., 741.), 1), wait(), scroll(END)],
        ),
        case("threads", vec![scroll(END)]),
        case(
            "threads-open",
            vec![
                scroll(END),
                wait(),
                Step::Click(at(992., 830.), 1),
                wait(),
                scroll(END),
            ],
        ),
        of("draft", "draft"),
        of("merged", "merged"),
        of("closed", "closed"),
        of("gitlab", "gitlab"),
        case("loading", vec![]),
        case("activity-loading", vec![]),
        case("failed", vec![]),
        case("phone", vec![]),
        of("phone-gitlab", "gitlab"),
    ]
}

fn told(name: &str, wire: &Value, now: f64) -> Told {
    let read = |value: &Value| value.clone();
    let messages: Vec<_> = serde_json::from_value(read(&wire["items"])).expect("messages");
    let messages = if name == "activity-loading" {
        vec![]
    } else {
        messages
    };
    let mut status = read(&wire["status"]);
    status["forge"] = read(&wire["forge"]);
    let status = serde_json::from_value(status).expect("a pull request");
    let forge = Forge::new(wire["forge"].as_str());
    let request = PullRequest::read(forge, &status, &messages, now).expect("a number");
    let stages = serde_json::from_value(read(&wire["pipeline"]["stages"])).unwrap_or_default();
    Told {
        shown: match name {
            "loading" => Shown::Loading,
            "failed" => Shown::Failed,
            _ => Shown::Request {
                request: Arc::new(request),
                waits_for_messages: name == "activity-loading",
            },
        },
        refreshes: Some(false),
        jobs: Some(Jobs::Known(stages)),
        takes_chat: true,
        explains_checks: true,
    }
}

fn main() {
    let mut arguments = env::args().skip(1);
    let folder: PathBuf = arguments.next().expect("a folder").into();
    let only = arguments.next().unwrap_or_default();
    let requests = fs::read_to_string(folder.join("pull-requests.json")).expect("pull requests");
    let requests: Value = serde_json::from_str(&requests).expect("JSON");
    let now = requests["now"].as_f64().expect("a time");
    for theme in [ThemeName::Light, ThemeName::Dark] {
        for case in cases() {
            if !case.name.contains(&only) {
                continue;
            }
            let name = format!("{}-{theme:?}-port.png", case.name).to_lowercase();
            let is_phone = case.name.starts_with("phone");
            // Where the mouse is over nothing.
            let away = if is_phone {
                point(px(5.), px(5.))
            } else {
                point(px(300.), px(300.))
            };
            let mut steps = vec![Step::MoveTo(away)];
            steps.extend(&case.steps);
            steps.push(Step::Wait(Duration::from_secs(1)));
            let area = match is_phone {
                true => size(px(390.), px(844.)),
                false => size(px(1200.), px(900.)),
            };
            let told = told(case.name, &requests["all"][case.request], now);
            picture_after(
                &steps,
                &folder.join(name),
                area,
                Preference::Always(theme),
                |window, cx| {
                    font::choose(&[UI.into()], &["Liberation Mono".into()], cx);
                    if is_phone {
                        cx.set_global(Pointer::Finger);
                    }
                    let panel = cx.new(|cx| Panel::new(window, cx));
                    panel.update(cx, |panel, cx| panel.tell(told, cx));
                    Page(panel)
                },
            );
        }
    }
}
