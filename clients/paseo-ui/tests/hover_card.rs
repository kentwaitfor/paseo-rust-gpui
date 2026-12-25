//! Details that a mouse gets beside something and a finger after a press, used without a window.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Pixels, Size, Stateful, Window, div, point, px, size};
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::floating::Align;
use paseo_ui::hover_card::{Around, HoverCard};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::Preference;

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));
const FIRST: Name = Name::new("first");
const SECOND: Name = Name::new("second");
const FIRST_CARD: Name = Name::new("first-card");
const SECOND_CARD: Name = Name::new("second-card");
const CONTENT: Name = Name::new("content");

#[derive(Default)]
struct Page {
    top: Pixels,
}

fn trigger(name: Name) -> Stateful<Div> {
    div().named(name).flex_none().size(px(20.))
}

fn content(around: Around, _: &Window, _: &App) -> AnyElement {
    let high = match around {
        Around::Card => px(50.),
        Around::Sheet => px(80.),
    };
    div().named(CONTENT).w(px(100.)).h(high).into_any_element()
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let card = |name: Name, card| {
            HoverCard::new(name.clone(), card, "Title", |_, _| trigger(name), content)
                .align(Align::Start)
        };
        div()
            .size_full()
            .pt(self.top + px(300.))
            .px(px(100.))
            .flex()
            .items_start()
            .gap(px(200.))
            .child(card(FIRST, FIRST_CARD))
            .child(card(SECOND, SECOND_CARD))
    }
}

fn open(size: Size<Pixels>, pointer: Pointer) -> Driver {
    let device = Device {
        pointer,
        ..Device::forgetful()
    };
    Driver::open_on(device, size, Preference::Auto, |_, _| Page::default())
}

fn wait(driver: &mut Driver, millis: u64) {
    driver.wait(Duration::from_millis(millis));
}

/// Pictures come one after another, so what moves has time for it.
fn settle(driver: &mut Driver) {
    for _ in 0..60 {
        wait(driver, 16);
    }
}

fn is_there(driver: &mut Driver, name: &Name) -> bool {
    driver.find(name).is_some()
}

#[test]
fn it_is_above_and_begins_where_its_trigger_does() {
    let mut driver = open(DESKTOP, Pointer::Mouse);
    driver.hover(&FIRST);
    let card = driver.find(&FIRST_CARD).expect("a card");
    assert_eq!((card.left(), card.bottom()), (px(100.), px(292.)));
    assert_eq!(card.size, size(px(102.), px(52.)));
}

#[test]
fn it_stays_while_the_mouse_is_on_it() {
    let mut driver = open(DESKTOP, Pointer::Mouse);
    driver.hover(&FIRST);
    // Between the two.
    driver.move_mouse(point(px(110.), px(296.)));
    wait(&mut driver, 500);
    driver.hover(&FIRST_CARD);
    wait(&mut driver, 500);
    assert!(is_there(&mut driver, &FIRST_CARD));

    driver.move_mouse(point(px(700.), px(700.)));
    wait(&mut driver, 90);
    assert!(is_there(&mut driver, &FIRST_CARD));
    wait(&mut driver, 10);
    wait(&mut driver, 80);
    assert!(!is_there(&mut driver, &FIRST_CARD));
}

#[test]
fn another_one_takes_its_place() {
    let mut driver = open(DESKTOP, Pointer::Mouse);
    driver.hover(&FIRST);
    driver.hover(&SECOND);
    wait(&mut driver, 80);
    assert!(!is_there(&mut driver, &FIRST_CARD));
    assert!(is_there(&mut driver, &SECOND_CARD));
}

#[test]
fn escape_closes_it() {
    let mut driver = open(DESKTOP, Pointer::Mouse);
    driver.hover(&FIRST);
    driver.press("escape");
    wait(&mut driver, 80);
    assert!(!is_there(&mut driver, &FIRST_CARD));
    // The mouse has to come again.
    driver.move_mouse(point(px(105.), px(305.)));
    assert!(!is_there(&mut driver, &FIRST_CARD));
    driver.move_mouse(point(px(700.), px(700.)));
    driver.hover(&FIRST);
    assert!(is_there(&mut driver, &FIRST_CARD));
}

/// Only the whole app knows what this key means.
fn tab(driver: &mut Driver) {
    driver.press("tab");
    driver.update(|window, cx| window.focus_next(cx));
    wait(driver, 0);
}

#[test]
fn the_keyboard_opens_it() {
    let mut driver = open(DESKTOP, Pointer::Mouse);
    tab(&mut driver);
    assert!(is_there(&mut driver, &FIRST_CARD));
    tab(&mut driver);
    wait(&mut driver, 200);
    wait(&mut driver, 80);
    assert!(!is_there(&mut driver, &FIRST_CARD));
    assert!(is_there(&mut driver, &SECOND_CARD));
}

#[test]
fn the_keys_open_it_again_after_escape() {
    let mut driver = open(DESKTOP, Pointer::Mouse);
    tab(&mut driver);
    for key in ["enter", "space", "down"] {
        driver.press("escape");
        settle(&mut driver);
        assert!(!is_there(&mut driver, &FIRST_CARD));
        driver.press(key);
        settle(&mut driver);
        assert!(is_there(&mut driver, &FIRST_CARD), "{key}");
    }
    // In a window of another size it may not fit.
    driver.resize(size(px(1000.), px(700.)));
    settle(&mut driver);
    assert!(!is_there(&mut driver, &FIRST_CARD));
}

#[test]
fn it_does_not_follow_what_scrolls_away() {
    let mut page = None;
    let mut driver = Driver::open(DESKTOP, Preference::Auto, |_, cx| {
        page = Some(cx.entity());
        Page::default()
    });
    let page = page.expect("it was opened");
    driver.hover(&FIRST);
    assert!(is_there(&mut driver, &FIRST_CARD));
    driver.update(|_, cx| {
        page.update(cx, |page, cx| {
            page.top = px(5.);
            cx.notify();
        });
    });
    wait(&mut driver, 0);
    wait(&mut driver, 80);
    assert!(!is_there(&mut driver, &FIRST_CARD));
}

#[test]
fn a_narrow_window_has_a_sheet_as_high_as_its_content() {
    let mut driver = open(PHONE, Pointer::Finger);
    driver.click(&FIRST);
    settle(&mut driver);
    let sheet = driver.find(&FIRST_CARD).expect("a sheet");
    let content = driver.find(&CONTENT).expect("its content");
    assert_eq!(content.size.height, px(80.));
    assert_eq!(content.left(), px(24.));
    assert_eq!((sheet.bottom(), content.bottom()), (px(844.), px(820.)));

    driver.press("escape");
    settle(&mut driver);
    assert!(!is_there(&mut driver, &FIRST_CARD));
}

#[test]
fn a_finger_opens_a_card_in_a_wide_window() {
    let mut driver = open(DESKTOP, Pointer::Finger);
    driver.click(&FIRST);
    let card = driver.find(&FIRST_CARD).expect("a card");
    assert_eq!((card.left(), card.bottom()), (px(100.), px(292.)));
    driver.click_at(point(px(700.), px(700.)));
    wait(&mut driver, 80);
    assert!(!is_there(&mut driver, &FIRST_CARD));
    // A second press on it does the same.
    driver.click(&FIRST);
    assert!(is_there(&mut driver, &FIRST_CARD));
    driver.click(&FIRST);
    wait(&mut driver, 80);
    assert!(!is_there(&mut driver, &FIRST_CARD));
}
