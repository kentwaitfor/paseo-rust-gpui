//! What comes over everything else, used without a window. Places and times are the original's,
//! measured with its form for a direct connection.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Bounds, Context, Entity, EventEmitter, Pixels, Role, SharedString, Size, Window, div, point,
};
use gpui::{px, size};
use paseo_ui::control::{Control, Ring};
use paseo_ui::driver::Driver;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{self, Name, Named};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));

const SHEET: Name = Name::new("sample");
const CARD: Name = Name::new("sample-card");
const BACKDROP: Name = Name::new("sample-backdrop");
const FIRST: Name = Name::new("first");
const SECOND: Name = Name::new("second");
const LAST: Name = Name::new("last");

struct Sample {
    is_busy: bool,
    /// How high its content is.
    height: f32,
}

impl EventEmitter<Done> for Sample {}

impl Filling for Sample {
    const COVERS: [f32; 2] = [0.8, 0.92];

    fn title(&self) -> SharedString {
        "A sample".into()
    }

    fn body(&mut self, _: Sizing, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let press = |name: Name| {
            Control::new(
                name.clone(),
                div().named(name).role(Role::Button),
                Ring::Missing,
            )
        };
        div()
            .h(px(self.height))
            .flex_none()
            .child(press(FIRST).h(px(20.)))
            .child(press(SECOND).h(px(20.)))
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let height = px(if sizing == Sizing::Touch { 44. } else { 32. });
        Control::new(LAST, div().named(LAST).role(Role::Button), Ring::Missing)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))))
            .h(height)
    }

    fn may_close(&self) -> bool {
        !self.is_busy
    }
}

struct Try {
    driver: Driver,
    shell: Entity<Shell>,
    sample: Entity<Sample>,
}

fn millis(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

impl Try {
    /// Opens a sheet with content of this height.
    fn open(window: Size<Pixels>, height: f32) -> Self {
        let mut shell = None;
        let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
            shell = Some(cx.entity());
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            shell
        });
        let shell = shell.unwrap();
        let sample = driver.update(|_, cx| {
            cx.new(|_| Sample {
                is_busy: false,
                height,
            })
        });
        let mut this = Self {
            driver,
            shell,
            sample,
        };
        this.show();
        this
    }

    fn show(&mut self) {
        let (shell, sample) = (self.shell.clone(), self.sample.clone());
        self.driver.update(|window, cx| {
            shell.update(cx, |shell, cx| shell.open_sheet(SHEET, sample, window, cx));
        });
        self.driver.wait(Duration::ZERO);
    }

    fn is_open(&mut self) -> bool {
        self.driver.find(&SHEET).is_some()
    }

    fn top(&mut self) -> f32 {
        self.driver.find(&CARD).expect("a card").top().into()
    }

    /// Lets the sheet arrive, a picture at a time.
    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(millis(16));
        }
    }

    #[track_caller]
    fn assert_place(&mut self, name: &Name, [x, y, width, height]: [f32; 4]) {
        let place = Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
        let found = self.driver.find(name).expect("an element");
        let near = |one: Pixels, two: Pixels| (one - two).abs() <= px(0.5);
        let fits = near(found.left(), place.left())
            && near(found.top(), place.top())
            && near(found.size.width, place.size.width)
            && near(found.size.height, place.size.height);
        assert!(fits, "{}: {found:?} instead of {place:?}", name.as_str());
    }
}

#[test]
fn a_wide_window_has_a_dialog_in_its_middle() {
    let mut open = Try::open(DESKTOP, 215.);
    open.settle();
    open.assert_place(&BACKDROP, [0., 0., 1200., 800.]);
    open.assert_place(&CARD, [340., 206.5, 520., 387.]);
    open.assert_place(&names::SHEET_CLOSE, [814., 226.5, 26., 26.]);
    open.assert_place(&FIRST, [365., 296.5, 470., 20.]);
    open.assert_place(&LAST, [365., 548.5, 470., 32.]);
}

#[test]
fn a_long_dialog_leaves_room_and_scrolls() {
    let mut open = Try::open(DESKTOP, 2000.);
    open.settle();
    // 85% of what is left between the margins.
    open.assert_place(&CARD, [340., 80.4, 520., 639.2]);
}

#[test]
fn the_dialog_fades_away_before_it_is_gone() {
    let mut open = Try::open(DESKTOP, 215.);
    open.settle();
    open.driver.click(&names::SHEET_CLOSE);
    open.driver.wait(millis(100));
    assert!(open.is_open());
    open.driver.wait(millis(61));
    open.driver.wait(Duration::ZERO);
    assert!(!open.is_open());
}

#[test]
fn escape_a_press_outside_and_the_filling_close_it() {
    let mut open = Try::open(DESKTOP, 215.);
    let ways: [fn(&mut Driver); 3] = [
        |driver| driver.press("escape"),
        |driver| driver.click_at(point(px(20.), px(400.))),
        |driver| driver.click(&LAST),
    ];
    for (at, close) in ways.into_iter().enumerate() {
        open.settle();
        assert!(open.is_open(), "{at}");
        close(&mut open.driver);
        open.settle();
        assert!(!open.is_open(), "{at}");
        open.show();
    }
}

#[test]
fn a_busy_one_stays() {
    for window in [DESKTOP, PHONE] {
        let mut open = Try::open(window, 215.);
        open.settle();
        let sample = open.sample.clone();
        open.driver
            .update(|_, cx| sample.update(cx, |sample, _| sample.is_busy = true));
        open.driver.press("escape");
        open.driver.click(&names::SHEET_CLOSE);
        open.settle();
        assert!(open.is_open());
    }
}

#[test]
fn the_keyboard_goes_around_in_the_dialog() {
    let mut open = Try::open(DESKTOP, 215.);
    open.settle();
    let around = [names::SHEET_CLOSE, FIRST, SECOND, LAST, names::SHEET_CLOSE];
    for name in &around {
        assert!(open.driver.has_focus(name), "{}", name.as_str());
        open.driver.press("tab");
    }
    // Now it is on the first one, and goes back over the start.
    open.driver.press("shift-tab");
    assert!(open.driver.has_focus(&names::SHEET_CLOSE));
    open.driver.press("shift-tab");
    assert!(open.driver.has_focus(&LAST));
}

#[test]
fn the_focus_goes_back_to_where_it_was() {
    let mut open = Try::open(DESKTOP, 215.);
    open.settle();
    open.driver.press("escape");
    open.settle();
    open.driver.press("tab");
    let opener = names::SIDEBAR_SEARCH;
    while !open.driver.has_focus(&opener) {
        open.driver.press("tab");
    }
    open.show();
    open.settle();
    assert!(open.driver.has_focus(&names::SHEET_CLOSE));
    open.driver.press("escape");
    assert!(open.driver.has_focus(&opener));
}

#[test]
fn what_is_behind_it_stays_as_it_is() {
    let mut open = Try::open(DESKTOP, 215.);
    open.settle();
    let before = open.driver.find(&names::SIDEBAR);
    open.driver.press("cmd-b ctrl-b");
    assert_eq!(open.driver.find(&names::SIDEBAR), before);
}

#[test]
fn a_phone_has_a_sheet_that_comes_from_below() {
    let mut open = Try::open(PHONE, 215.);
    assert!(open.top() > 800.);
    open.settle();
    open.assert_place(&CARD, [0., 168.8, 390., 675.2]);
    open.assert_place(&names::SHEET_HANDLE, [0., 168.8, 390., 24.]);
    open.assert_place(&FIRST, [24., 281.8, 342., 20.]);
    open.assert_place(&LAST, [24., 787.8, 342., 44.]);
    open.driver.click_at(point(px(100.), px(50.)));
    open.settle();
    assert!(!open.is_open());
}

/// Measured in the original at four places on the way up.
#[test]
fn a_sheet_closed_on_its_way_up_is_gone_at_once() {
    let mut open = Try::open(PHONE, 215.);
    for pictures in [2, 4, 8, 16] {
        for _ in 0..pictures {
            open.driver.wait(millis(16));
        }
        let top = open.top();
        assert!(top > 169.5, "{top}");
        open.driver.press("escape");
        open.driver.wait(millis(16));
        open.driver.wait(Duration::ZERO);
        assert!(!open.is_open(), "{pictures}");
        open.show();
    }
    // Once it has arrived, it goes down.
    open.settle();
    open.driver.press("escape");
    for _ in 0..5 {
        open.driver.wait(millis(16));
    }
    let top = open.top();
    assert!((200. ..800.).contains(&top), "{top}");
    open.settle();
    assert!(!open.is_open());
}

#[test]
fn a_finger_throws_the_sheet_away_on_its_way_up() {
    let mut open = Try::open(PHONE, 215.);
    for _ in 0..12 {
        open.driver.wait(millis(16));
    }
    open.driver
        .touch(point(px(200.), px(700.)), &[(0., 60.); 6], millis(16));
    open.driver.lift(false);
    open.driver.wait(millis(16));
    open.driver.wait(millis(16));
    assert!(open.is_open());
    open.settle();
    assert!(!open.is_open());
}

#[test]
fn a_finger_moves_the_sheet_between_its_stops() {
    let mut open = Try::open(PHONE, 215.);
    open.settle();
    let every = millis(16);
    let start = point(px(200.), px(500.));
    // It follows, and goes on to the higher stop.
    open.driver
        .touch(start, &[(0., -12.), (0., -30.), (0., -30.)], every);
    assert!((open.top() - 108.8).abs() < 13., "{}", open.top());
    open.driver.wait(millis(100));
    open.driver.lift(false);
    open.settle();
    open.assert_place(&CARD, [0., 67.5, 390., 776.5]);
    // Far down it closes.
    let far = [(0., 60.); 9];
    open.driver.touch(start, &far, every);
    open.driver.wait(millis(100));
    open.driver.lift(false);
    open.settle();
    assert!(!open.is_open());
}

#[test]
fn the_mouse_moves_the_sheet_too() {
    let mut open = Try::open(PHONE, 215.);
    open.settle();
    open.driver.drag_down(&names::SHEET_HANDLE, 60);
    open.settle();
    assert_eq!(open.top().round(), 169.);
    open.driver.drag_down(&names::SHEET_HANDLE, 500);
    open.settle();
    assert!(!open.is_open());
}

#[test]
fn a_busy_sheet_comes_back_from_a_finger() {
    let mut open = Try::open(PHONE, 215.);
    open.settle();
    let sample = open.sample.clone();
    open.driver
        .update(|_, cx| sample.update(cx, |sample, _| sample.is_busy = true));
    open.driver.drag_down(&names::SHEET_HANDLE, 500);
    open.settle();
    open.assert_place(&CARD, [0., 168.8, 390., 675.2]);
}

#[test]
fn a_window_that_changes_its_size_changes_the_shape() {
    let mut open = Try::open(DESKTOP, 215.);
    open.settle();
    open.driver.resize(PHONE);
    open.settle();
    open.assert_place(&CARD, [0., 168.8, 390., 675.2]);
    open.driver.resize(size(px(390.), px(600.)));
    open.settle();
    open.assert_place(&CARD, [0., 120., 390., 480.]);
    open.driver.resize(DESKTOP);
    open.settle();
    open.assert_place(&CARD, [340., 206.5, 520., 387.]);
}
