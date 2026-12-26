//! While something is dragged, everything has to be where it is in the original, and after it too.
//!
//! `clients/compare/measure-dragging.mjs` measured it there.

#[allow(dead_code, reason = "the other test uses the rest")]
mod sample;

use std::time::Duration;

use gpui::{Entity, Modifiers, MouseButton, PlatformInput, Point, point, px};
use paseo_ui::driver::Driver;
use paseo_ui::pointer::Pointer;
use paseo_workspaces::{HostId, ProjectKey, Sort, WorkspaceKey};
use paseo_workspaces_view::ListEvent;
use sample::{App, Look, look, named, started};
use serde::Deserialize;
use serde_json::{Map, Value};

/// So long the original had after every step.
const REST: Duration = Duration::from_millis(400);
const FRAME: Duration = Duration::from_millis(10);

#[derive(Deserialize)]
struct Drag {
    name: String,
    size: [f32; 2],
    sort: String,
    from: String,
    /// How long a finger rests first. Without it, it is the mouse.
    hold: Option<u64>,
    steps: Vec<(f32, f32)>,
    ends: String,
    /// Before it, after each step, and at the end.
    seen: Vec<Map<String, Value>>,
    /// What the original wrote down then.
    kept: Kept,
    opened: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    project_order: Vec<String>,
    pinned_workspace_order: Vec<String>,
    workspace_order_by_project: Map<String, Value>,
}

fn drags() -> Vec<Drag> {
    serde_json::from_str(include_str!("original-dragging.json")).expect("a measurement")
}

fn drag(name: &str) -> Drag {
    drags()
        .into_iter()
        .find(|drag| drag.name == name)
        .expect(name)
}

struct Run {
    driver: Driver,
    app: Entity<App>,
    at: Point<gpui::Pixels>,
    is_down: bool,
}

impl Run {
    fn start(drag: &Drag) -> Self {
        let look = Look {
            size: drag.size,
            ..look("projects")
        };
        let (mut driver, app) = started(&look);
        driver.update(|_, cx| {
            if drag.hold.is_some() {
                cx.set_global(Pointer::Finger);
            }
            app.update(cx, |app, cx| {
                if drag.sort == "manual" {
                    app.arrangement.sort = Sort::Manual;
                }
                app.show(cx);
            });
        });
        let at = driver
            .find(&named(&drag.from))
            .expect("it is there")
            .center();
        Self {
            driver,
            app,
            at,
            is_down: false,
        }
    }

    fn mouse(&mut self, event: impl gpui::InputEvent) {
        let event: PlatformInput = event.to_platform_input();
        self.driver.update(|window, cx| {
            window.dispatch_event(event, cx);
        });
    }

    fn hold(&mut self, drag: &Drag) {
        self.is_down = true;
        if let Some(time) = drag.hold {
            self.driver.touch(self.at, &[], FRAME);
            self.rest(Duration::from_millis(time));
        } else {
            self.driver.move_mouse(self.at);
            self.mouse(gpui::MouseDownEvent {
                button: MouseButton::Left,
                position: self.at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            });
        }
    }

    fn step(&mut self, (right, down): (f32, f32), by_finger: bool) {
        self.at += point(px(right), px(down));
        if by_finger {
            self.driver.go_on(self.at);
        } else {
            self.mouse(gpui::MouseMoveEvent {
                position: self.at,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            });
        }
    }

    fn rest(&mut self, time: Duration) {
        for _ in 0..time.as_millis() / FRAME.as_millis() {
            self.driver.wait(FRAME);
        }
    }

    fn end(&mut self, drag: &Drag) {
        if drag.ends == "escape" {
            self.driver.press("escape");
        }
        if drag.hold.is_some() {
            self.driver.lift(false);
        } else {
            self.mouse(gpui::MouseUpEvent {
                button: MouseButton::Left,
                position: self.at,
                modifiers: Modifiers::default(),
                click_count: 1,
            });
        }
    }

    /// What is not where it is in the original.
    fn wrong(&mut self, drag: &Drag, step: usize) -> Vec<String> {
        let seen = drag.seen[step].iter();
        let wrong = seen.filter_map(|(name, place)| {
            let theirs: [f32; 4] = serde_json::from_value(place.clone()).expect("four numbers");
            let ours = self.driver.find(&named(name));
            // GPUI draws at whole pixels, so the rows of an enlarged project can't be nearer.
            let is_enlarged = theirs[2] > drag.seen[0][name][2].as_f64().expect("a width") as f32;
            let is_in_project = is_enlarged && drag.from.contains("project") && *name != drag.from;
            let most = if is_in_project { 2. } else { 1.01 };
            let middles = |place: gpui::Bounds<gpui::Pixels>| {
                [place.center().x, place.center().y].map(f32::from)
            };
            let ours = ours.map(middles);
            // What grows does so on all sides, so its middle tells enough.
            let theirs = [theirs[0] + theirs[2] / 2., theirs[1] + theirs[3] / 2.];
            let is_near = ours.is_some_and(|ours| {
                (ours[0] - theirs[0]).abs() <= 0.5 && (ours[1] - theirs[1]).abs() <= most
            });
            let place = format!("{}, {step}, {name}", drag.name);
            (!is_near).then(|| format!("{place}: {ours:?} instead of {theirs:?}"))
        });
        wrong.collect()
    }
}

/// Everything until the end, and what was in another place than in the original.
fn all(drag: &Drag) -> (Run, Vec<String>) {
    let mut run = Run::start(drag);
    let mut wrong = run.wrong(drag, 0);
    run.hold(drag);
    if drag.hold.is_some() && drag.steps.is_empty() {
        wrong.extend(run.wrong(drag, 1));
    }
    for (number, step) in drag.steps.iter().enumerate() {
        run.step(*step, drag.hold.is_some());
        run.rest(REST);
        wrong.extend(run.wrong(drag, number + 1));
    }
    run.end(drag);
    run.rest(REST);
    wrong.extend(run.wrong(drag, drag.seen.len() - 1));
    (run, wrong)
}

/// What it did when it was over, and nothing else.
fn check_end(run: &mut Run, drag: &Drag) {
    let name = &drag.name;
    let (order, events) = run.driver.update(|_, cx| {
        let app = run.app.read(cx);
        (app.arrangement.order.clone(), app.events.clone())
    });
    let texts =
        |keys: &[WorkspaceKey]| -> Vec<_> { keys.iter().map(ToString::to_string).collect() };
    let projects = order.projects.iter();
    let projects: Vec<_> = projects.map(|ProjectKey(key)| key.clone()).collect();
    assert_eq!(projects, drag.kept.project_order, "{name}");
    assert_eq!(
        texts(&order.pinned),
        drag.kept.pinned_workspace_order,
        "{name}"
    );
    let workspaces = order.workspaces.iter();
    let workspaces: Map<_, _> = workspaces
        .map(|(ProjectKey(project), own)| (project.clone(), Value::from(texts(own))))
        .collect();
    assert_eq!(workspaces, drag.kept.workspace_order_by_project, "{name}");
    let others = events.into_iter();
    let others = others.filter(|event| !matches!(event, ListEvent::Reorder(_)));
    let open = |id: &String| {
        ListEvent::Open(WorkspaceKey {
            host: HostId("srv_parity".into()),
            id: id.clone(),
        })
    };
    let wanted: Vec<_> = drag.opened.iter().map(open).collect();
    assert_eq!(others.collect::<Vec<_>>(), wanted, "{name}");
}

fn check(names: &[&str]) {
    let mut wrong = vec![];
    for name in names {
        let drag = drag(name);
        let (mut run, own) = all(&drag);
        wrong.extend(own);
        check_end(&mut run, &drag);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn rows_move_as_in_the_original() {
    check(&[
        "pinned-down",
        "pinned-up",
        "ordinary",
        "workspaces",
        "workspaces-far",
        "escape",
    ]);
}

#[test]
fn projects_move_as_in_the_original() {
    check(&["projects-up"]);
}

/// How far the list scrolls by itself depends on the time that passes, so that can be compared only
/// roughly. The last project even goes on past the end, in the original too.
#[test]
fn what_is_dragged_to_the_edge_scrolls_the_list() {
    for (name, exact, other) in [
        ("projects", 3, "sidebar-workspace-row-srv_parity:w1"),
        ("scrolls", 1, "sidebar-workspace-row-srv_parity:w2"),
    ] {
        let drag = drag(name);
        let mut run = Run::start(&drag);
        let mut wrong = run.wrong(&drag, 0);
        run.hold(&drag);
        for (number, step) in drag.steps.iter().enumerate() {
            run.step(*step, false);
            run.rest(REST);
            if number < exact {
                wrong.extend(run.wrong(&drag, number + 1));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        let last = &drag.seen[drag.steps.len()];
        let mut miss = |name: &str| {
            let theirs = last[name][1].as_f64().expect("a number") as f32;
            let ours = run.driver.find(&named(name)).expect("it is there");
            f32::from(ours.top()) - theirs
        };
        // What the user holds stays at the mouse. The original is one move behind.
        assert!(miss(&drag.from).abs() < 16., "{name}: {}", miss(&drag.from));
        assert!(
            (0. ..250.).contains(&miss(other)),
            "{name}: {}",
            miss(other)
        );
        run.end(&drag);
        run.rest(REST);
        check_end(&mut run, &drag);
    }
}

#[test]
fn a_finger_has_to_rest_first() {
    check(&["phone", "phone-short", "phone-hold"]);
}
