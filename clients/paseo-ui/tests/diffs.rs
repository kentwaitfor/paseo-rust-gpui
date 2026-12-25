//! The page of changed files, used without a window. The files are those of `tests/diffs`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, Subscription, point, px, size,
};
use paseo_content::changes::Kind;
use paseo_content::diff::{Arrangement, Body, Change, File, Hunk, Line, Span};
use paseo_ui::content::{Choices, Diffs, DiffsEvent};
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, SCROLLBAR_GRAB, diff_header};
use paseo_ui::theme::Preference;

#[path = "diffs/mod.rs"]
mod data;

struct Person {
    driver: Driver,
    diffs: Entity<Diffs>,
    told: Rc<RefCell<Vec<DiffsEvent>>>,
    _told: Subscription,
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

impl Person {
    fn reads(files: Vec<Arc<File>>) -> Self {
        let shown = Rc::new(RefCell::new(None));
        let view = shown.clone();
        let window = size(px(800.), px(692.));
        let mut driver = Driver::open(window, Preference::Auto, move |_, cx| {
            *view.borrow_mut() = Some(cx.entity());
            let choices = Choices {
                ui: "Sans".into(),
                mono: "Mono".into(),
                syntax: paseo_highlight::Theme::One,
            };
            Diffs::new(files, choices, cx)
        });
        let diffs: Entity<Diffs> = shown.take().expect("the driver drew it");
        let told = Rc::new(RefCell::new(Vec::new()));
        let events = told.clone();
        let subscription = driver.update(|_, cx| {
            cx.subscribe(&diffs, move |_, event, _| {
                events.borrow_mut().push(event.clone())
            })
        });
        Self {
            driver,
            diffs,
            told,
            _told: subscription,
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Diffs, &mut gpui::Context<Diffs>)) {
        let diffs = self.diffs.clone();
        self.driver.update(|_, cx| diffs.update(cx, change));
    }

    fn event(&mut self, event: impl gpui::InputEvent) {
        let event: PlatformInput = event.to_platform_input();
        self.driver
            .update(|window, cx| window.dispatch_event(event, cx));
    }

    fn down(&mut self, position: Point<Pixels>, click_count: usize) {
        self.event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count,
            ..MouseDownEvent::default()
        });
    }

    fn drag_to(&mut self, position: Point<Pixels>) {
        self.event(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        });
    }

    fn up(&mut self, position: Point<Pixels>, click_count: usize) {
        self.event(MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count,
            ..MouseUpEvent::default()
        });
    }

    fn click(&mut self, position: Point<Pixels>, count: usize) {
        for count in 1..=count {
            self.down(position, count);
            self.up(position, count);
        }
    }

    fn scroll(&mut self, position: Point<Pixels>, by: Point<Pixels>) {
        self.driver.move_mouse(position);
        self.event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(-by),
            ..ScrollEvent::default()
        });
    }

    /// What copying puts on the clipboard, or nothing if nothing is selected.
    fn copies(&mut self) -> Option<String> {
        self.driver.update(|_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()))
        });
        let keys = if cfg!(target_os = "macos") {
            "cmd-c"
        } else {
            "ctrl-c"
        };
        self.driver.press(keys);
        let text = self
            .driver
            .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        text.filter(|text| text != "before")
    }

    fn top(&mut self, name: &Name) -> f32 {
        self.driver.find(name).expect("it is in sight").top().into()
    }
}

#[test]
fn a_press_on_a_header_folds_the_file() {
    let mut person = Person::reads(data::files());
    assert_eq!(person.top(&diff_header(1)), 73.);
    person.driver.click(&diff_header(0));
    assert_eq!(person.top(&diff_header(1)), 30.);
    let path = "assets/picture.bin".to_owned();
    assert_eq!(person.told.take(), [DiffsEvent::Pressed { path }]);
    let heard = person.driver.heard(&diff_header(0)).expect("it is there");
    assert_eq!(heard.label.as_deref(), Some("assets/picture.bin, +0, -0"));
    person.driver.click(&diff_header(0));
    assert_eq!(person.top(&diff_header(1)), 73.);
}

#[test]
fn the_files_of_a_commit_stay_open() {
    let mut person = Person::reads(data::files());
    person.change(|diffs, cx| {
        let choices = Choices {
            ui: "Sans".into(),
            mono: "Mono".into(),
            syntax: paseo_highlight::Theme::One,
        };
        *diffs = Diffs::new(data::files(), choices, cx).unfoldable();
        cx.notify();
    });
    person.driver.click(&diff_header(0));
    assert_eq!(person.top(&diff_header(1)), 73.);
    assert_eq!(person.told.take(), []);
}

#[test]
fn a_header_stays_until_the_next_one_pushes_it_out() {
    let mut person = Person::reads(data::files());
    person.scroll(at(300., 300.), at(0., 20.));
    assert_eq!(person.top(&diff_header(0)), 0.);
    person.scroll(at(300., 300.), at(0., 33.));
    assert_eq!(person.top(&diff_header(0)), -10.);
    assert_eq!(person.top(&diff_header(1)), 20.);
}

#[test]
fn a_file_can_be_asked_for_though_it_is_closed() {
    let mut person = Person::reads(data::files());
    person.change(|diffs, cx| diffs.set_collapsed(["src/count.ts".to_owned()].into(), cx));
    person.change(|diffs, cx| diffs.show_file("src/count.ts", cx));
    assert_eq!(person.top(&diff_header(4)), 0.);
    let diffs = person.diffs.clone();
    let is_open = person
        .driver
        .update(|_, cx| diffs.read(cx).collapsed().is_empty());
    assert!(is_open);
}

#[test]
fn what_is_dragged_over_is_copied_without_numbers() {
    let mut person = Person::reads(data::files());
    // From the start of the second line of legacy.py to the end of the fifth.
    person.down(at(37., 220.), 1);
    person.drag_to(at(700., 275.));
    person.up(at(700., 275.), 1);
    let copied = "    print(\"gone\")\n\n\nif __name__ == \"__main__\":";
    assert_eq!(person.copies().as_deref(), Some(copied));
    // The first click only takes the selection away.
    person.click(at(60., 220.), 1);
    assert_eq!(person.copies(), None);
}

#[test]
fn more_clicks_select_words_and_lines() {
    let mut person = Person::reads(data::files());
    person.click(at(37., 202.), 2);
    assert_eq!(person.copies().as_deref(), Some("def"));
    person.click(at(37., 202.), 3);
    assert_eq!(person.copies().as_deref(), Some("def main():"));
    person.driver.press("escape");
    assert_eq!(person.copies(), None);
}

#[test]
fn side_by_side_everything_is_one_side() {
    let mut person = Person::reads(data::files());
    person.change(|diffs, cx| diffs.set_arrangement(Arrangement::Split, cx));
    person.click(at(60., 202.), 1);
    person.driver.press("ctrl-a");
    let copied = person.copies().expect("everything");
    assert!(copied.contains("import { read } from"));
    assert!(!copied.contains("import type"));
    // Another arrangement has other places.
    person.change(|diffs, cx| diffs.set_arrangement(Arrangement::Unified, cx));
    assert_eq!(person.copies(), None);
}

#[test]
fn a_menu_is_left_to_others() {
    let mut person = Person::reads(data::files());
    let press = |position| MouseDownEvent {
        button: MouseButton::Right,
        position,
        click_count: 1,
        ..MouseDownEvent::default()
    };
    person.event(press(at(60., 202.)));
    person.event(press(at(60., 10.)));
    let menus = [
        DiffsEvent::TextMenu { at: at(60., 202.) },
        DiffsEvent::HeaderMenu {
            path: "assets/picture.bin".into(),
            at: at(60., 10.),
        },
    ];
    assert_eq!(person.told.take(), menus);
}

#[test]
fn the_bar_scrolls_the_page() {
    let mut person = Person::reads(data::files());
    let start = person.top(&SCROLLBAR_GRAB);
    let place = person.driver.find(&SCROLLBAR_GRAB).expect("it is long");
    person.down(place.center(), 1);
    person.drag_to(place.center() + at(-100., 50.));
    assert_eq!(person.top(&SCROLLBAR_GRAB), start + 50.);
    person.up(place.center() + at(-100., 50.), 1);
    person.drag_to(place.center());
    assert_eq!(person.top(&SCROLLBAR_GRAB), start + 50.);
}

#[test]
fn lines_are_broken_again_once_the_size_rests() {
    let mut person = Person::reads(data::files());
    person.change(|diffs, cx| diffs.set_wraps(true, cx));
    let before = person.top(&diff_header(3));
    person.driver.resize(size(px(100.), px(692.)));
    assert_eq!(person.top(&diff_header(3)), before);
    person.driver.wait(Duration::from_millis(130));
    assert!(person.top(&diff_header(3)) > before);
}

#[test]
fn a_very_long_line_does_not_stop_anybody() {
    let text = "let a = [1, 2, 3].map((x) => x + 1); ".repeat(30_000);
    let line = Line {
        kind: Kind::Added,
        text,
        pieces: Vec::new(),
    };
    let span = Span { start: 1, count: 1 };
    let file = File {
        path: "bundle.js".into(),
        old_path: None,
        change: Change::Added,
        additions: 1,
        deletions: 0,
        body: Body::Hunks(vec![Hunk {
            old: span,
            new: span,
            lines: vec![line],
        }]),
    };
    let start = Instant::now();
    let mut person = Person::reads(vec![Arc::new(file)]);
    person.scroll(at(300., 60.), at(2_000_000., 0.));
    person.driver.wait(Duration::from_millis(10));
    // It takes far less, but this also runs on busy machines.
    assert!(start.elapsed() < Duration::from_secs(20));
    println!("{:?}", start.elapsed());
}
