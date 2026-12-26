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

/// Where a letter begins in a file of [`written`] with less than ten lines. Halves are between two
/// letters.
fn letter(line: usize, letter: f32) -> Point<Pixels> {
    at(36. + 7.2 * letter, 57. + 18. * line as f32)
}

/// The same on the right side of two.
fn right(line: usize, at: f32) -> Point<Pixels> {
    letter(line, at) + self::at(400., 0.)
}

/// A new file with these lines.
fn written(lines: &[&str]) -> Arc<File> {
    let count = lines.len() as u64;
    let line = |kind, text: &str| Line {
        kind,
        text: text.to_owned(),
        pieces: vec![],
    };
    let header = line(Kind::Header, "@@ -0,0 +1 @@");
    let added = lines.iter().map(|text| line(Kind::Added, text));
    Arc::new(File {
        path: "src/new.rs".into(),
        old_path: None,
        change: Change::Added,
        additions: count,
        deletions: 0,
        body: Body::Hunks(vec![Hunk {
            old: Span { start: 0, count: 0 },
            new: Span { start: 1, count },
            lines: std::iter::once(header).chain(added).collect(),
        }]),
    })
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

    /// Presses `count` times, and moves on to the second place during the last one. It gives back
    /// what copying gives then.
    fn drags(&mut self, count: usize, from: Point<Pixels>, to: Point<Pixels>) -> Option<String> {
        self.click(from, count - 1);
        self.down(from, count);
        self.drag_to(to);
        self.up(to, count);
        self.copies()
    }

    fn writes(&mut self, arrangement: Arrangement, wraps: bool) {
        self.change(|diffs, cx| {
            diffs.set_arrangement(arrangement, cx);
            diffs.set_wraps(wraps, cx);
        });
        self.driver.wait(Duration::from_millis(20));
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

#[test]
fn another_drag_takes_the_place_of_the_first() {
    let mut person = Person::reads(vec![written(&["ABCDE", "FGHIJ"])]);
    let on = person.drags(1, letter(0, 2.), letter(1, 3.));
    assert_eq!(on.as_deref(), Some("CDE\nFGH"));
    let back = person.drags(1, letter(1, 5.), letter(0, 3.));
    assert_eq!(back.as_deref(), Some("DE\nFGHIJ"));
}

#[test]
fn two_clicks_take_the_word_that_they_are_on() {
    let mut person = Person::reads(vec![written(&["call(foo bar)"])]);
    for (place, word) in [(3.75, "call"), (4.1, "("), (6., "foo")] {
        person.click(letter(0, place), 2);
        assert_eq!(person.copies().as_deref(), Some(word), "{place}");
    }
}

#[test]
fn a_drag_after_two_clicks_goes_on_in_words() {
    let mut person = Person::reads(vec![written(&["alpha bravo charlie", "delta echo"])]);
    for (from, to, words) in [
        (letter(0, 8.), letter(0, 14.), "bravo charlie"),
        (letter(0, 14.), letter(0, 2.), "alpha bravo charlie"),
        (letter(0, 14.), letter(1, 1.), "charlie\ndelta"),
        (letter(1, 7.), letter(0, 14.), "charlie\ndelta echo"),
    ] {
        assert_eq!(person.drags(2, from, to).as_deref(), Some(words));
    }
}

#[test]
fn a_drag_after_three_clicks_goes_on_in_lines() {
    let mut person = Person::reads(vec![written(&["alpha", "bravo", "charlie"])]);
    for (from, to) in [(0, 2), (2, 0)] {
        let lines = person.drags(3, letter(from, 2.), letter(to, 3.));
        assert_eq!(lines.as_deref(), Some("alpha\nbravo\ncharlie"));
    }
}

#[test]
fn a_drag_stays_on_its_side() {
    let mut person = Person::reads(vec![written(&["RIGHT-ONE", "RIGHT-TWO"])]);
    person.writes(Arrangement::Split, false);
    for (count, from, to, text) in [
        (1, right(0, 1.), right(1, 5.), "IGHT-ONE\nRIGHT"),
        (2, right(0, 7.), right(1, 3.), "ONE\nRIGHT"),
        (3, right(1, 3.), right(0, 4.), "RIGHT-ONE\nRIGHT-TWO"),
    ] {
        assert_eq!(person.drags(count, from, to).as_deref(), Some(text));
    }
}

#[test]
fn a_broken_line_is_copied_in_one_piece() {
    let letters: String = ('a'..='z').cycle().take(300).collect();
    let mut person = Person::reads(vec![written(&[&letters])]);
    person.writes(Arrangement::Unified, true);
    let rest = person.drags(1, letter(1, 0.), letter(2, 200.));
    let rest = rest.expect("there is a second row");
    let row = letters.len() - rest.len();
    assert!(row > 50 && letters.ends_with(&rest), "{row}");
    let part = person.drags(1, letter(0, 35.), letter(1, 20.));
    assert_eq!(part.as_deref(), Some(&letters[35..row + 20]));
    person.click(letter(1, 20.), 3);
    assert_eq!(person.copies().as_deref(), Some(letters.as_str()));

    let words = format!("{}bravo charlie", "alpha ".repeat(40));
    let mut person = Person::reads(vec![written(&[&words])]);
    person.writes(Arrangement::Unified, true);
    // From the second row to the end, which is in the third.
    let text = person.drags(2, letter(1, 1.), letter(2, 200.));
    let text = text.expect("some words");
    assert!(words.ends_with(&text) && text.starts_with("alpha "));
}

#[test]
fn a_line_is_where_it_was_scrolled_to() {
    let digits = "0123456789".repeat(50);
    let mut person = Person::reads(vec![written(&[&digits])]);
    let header = person.top(&diff_header(0));
    person.scroll(letter(0, 5.), at(72., 0.));
    assert_eq!(person.top(&diff_header(0)), header);
    let text = person.drags(1, letter(0, 38.), letter(0, 48.));
    assert_eq!(text.as_deref(), Some(&digits[48..58]));
    // It is still there after the file was closed.
    person.driver.click(&diff_header(0));
    assert_eq!(person.copies(), None);
    person.driver.click(&diff_header(0));
    let rest = person.drags(1, letter(0, 0.), letter(0, 10.));
    assert_eq!(rest.as_deref(), Some(&digits[10..20]));
}

#[test]
fn closing_a_file_ends_the_selection_of_another() {
    let mut person = Person::reads(data::files());
    person.click(at(37., 202.), 2);
    assert!(person.copies().is_some());
    person.driver.click(&diff_header(0));
    assert_eq!(person.copies(), None);
}

#[test]
fn a_header_is_selected_by_its_menu_too() {
    let mut person = Person::reads(data::files());
    let selected = |person: &mut Person| {
        let headers = 0..4;
        let mut is_selected = |at: &usize| {
            let heard = person.driver.heard(&diff_header(*at));
            heard.is_some_and(|header| header.is_selected)
        };
        headers.filter(&mut is_selected).collect::<Vec<_>>()
    };
    assert_eq!(selected(&mut person), [0; 0]);
    let second = person.top(&diff_header(1));
    person.driver.right_click(&diff_header(0));
    assert_eq!(selected(&mut person), [0]);
    person.driver.rest(&diff_header(1));
    assert_eq!(selected(&mut person), [1]);
    // Nothing was closed by that.
    assert_eq!(person.top(&diff_header(1)), second);
    person.driver.click(&diff_header(0));
    assert_eq!(selected(&mut person), [0]);
}

#[test]
fn only_what_is_in_sight_is_there() {
    let file = written(&["one"]);
    let files = (0..2_000).map(|at| {
        Arc::new(File {
            path: format!("src/{at:04}.rs"),
            ..(*file).clone()
        })
    });
    let mut person = Person::reads(files.collect());
    let seen = |person: &mut Person| {
        let mut is_there = |at: &usize| person.driver.find(&diff_header(*at)).is_some();
        (0..2_000).filter(&mut is_there).collect::<Vec<_>>()
    };
    let first = seen(&mut person);
    assert!(first[0] == 0 && first.len() < 30, "{first:?}");
    person.scroll(at(300., 300.), at(0., 1_000_000.));
    let last = seen(&mut person);
    assert!(
        last.ends_with(&[1_999]) && last.len() < 30 && last[0] > 1_900,
        "{last:?}"
    );
}
