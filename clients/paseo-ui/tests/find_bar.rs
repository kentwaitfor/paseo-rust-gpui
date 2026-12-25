//! Uses the bar for finding a text as a person would.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, div, px, size};
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::find_bar::{FindBar, FindEvent, Found, Names};
use paseo_ui::names::Name;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::theme::Preference;

const WINDOW: Size<Pixels> = size(px(1000.), px(600.));
const BAR: Name = Name::new("bar");

struct Page {
    bar: Entity<FindBar>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.bar.clone())
    }
}

struct Seeker {
    driver: Driver,
    bar: Entity<FindBar>,
    heard: Rc<RefCell<Vec<FindEvent>>>,
}

impl Seeker {
    fn on(keyboard: Keyboard, window: Size<Pixels>) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let (out, events) = (made.clone(), heard.clone());
        let device = Device {
            keyboard,
            ..Device::forgetful()
        };
        let driver = Driver::open_on(device, window, Preference::Auto, move |window, cx| {
            let bar = cx.new(|cx| FindBar::new(BAR, window, cx));
            cx.subscribe(&bar, move |_, _, event: &FindEvent, _| {
                events.borrow_mut().push(*event);
            })
            .detach();
            out.replace(Some(bar.clone()));
            Page { bar }
        });
        let bar = made.take().expect("it was made");
        let mut seeker = Self { driver, bar, heard };
        seeker.focus();
        seeker
    }

    fn new() -> Self {
        Self::on(Keyboard::Other, WINDOW)
    }

    fn focus(&mut self) {
        let bar = self.bar.clone();
        self.driver
            .update(|window, cx| bar.update(cx, |bar, cx| bar.focus(window, cx)));
    }

    fn text(&mut self) -> String {
        let bar = self.bar.clone();
        self.driver.update(|_, cx| bar.read(cx).text(cx).to_owned())
    }

    fn found(&mut self, chosen: Option<usize>, total: usize, has_more: bool) -> String {
        self.shown(Found::Matches {
            chosen,
            total,
            has_more,
        })
    }

    fn shown(&mut self, found: Found) -> String {
        let bar = self.bar.clone();
        self.driver
            .update(|_, cx| bar.update(cx, |bar, cx| bar.show(found, cx)));
        let heard = self.driver.heard(&Names::found(&BAR));
        heard.expect("it is there").value.unwrap_or_default()
    }

    fn after(&mut self, keys: &str) -> Vec<FindEvent> {
        self.heard.take();
        self.driver.press(keys);
        self.heard.take()
    }

    fn after_click(&mut self, name: fn(&Name) -> Name) -> Vec<FindEvent> {
        self.heard.take();
        self.driver.click(&name(&BAR));
        self.heard.take()
    }
}

#[test]
fn the_keys_search_and_close() {
    let mut seeker = Seeker::new();
    seeker.driver.type_text("ab");
    assert_eq!(seeker.heard.take(), [FindEvent::Changed; 2]);
    assert_eq!(seeker.text(), "ab");
    assert_eq!(seeker.after("enter"), [FindEvent::Next]);
    assert_eq!(seeker.after("shift-enter"), [FindEvent::Previous]);
    assert_eq!(seeker.after("escape"), [FindEvent::Close]);
    assert_eq!(seeker.text(), "ab");
}

#[test]
fn the_key_for_finding_starts_over() {
    let mut seeker = Seeker::new();
    seeker.driver.type_text("ab");
    assert_eq!(seeker.after("ctrl-f"), []);
    seeker.driver.type_text("c");
    assert_eq!(seeker.text(), "c");
    // On a Mac, this one moves the caret.
    let mut seeker = Seeker::on(Keyboard::Mac, WINDOW);
    seeker.driver.type_text("ab");
    seeker.driver.press("left left ctrl-f");
    seeker.driver.type_text("c");
    assert_eq!(seeker.text(), "acb");
    seeker.driver.press("cmd-f");
    seeker.driver.type_text("d");
    assert_eq!(seeker.text(), "d");
}

#[test]
fn it_says_how_many_there_are() {
    let mut seeker = Seeker::new();
    assert_eq!(seeker.found(None, 0, false), "No matches");
    assert_eq!(seeker.found(Some(1), 12, false), "2 of 12");
    assert_eq!(seeker.found(Some(1), 20_000, true), "2 of 20000+");
    assert_eq!(seeker.found(None, 20_000, true), "20000+ matches");
    assert_eq!(seeker.shown(Found::Searching), "Searching…");
    assert_eq!(seeker.shown(Found::Loading), "Loading…");
    assert_eq!(seeker.shown(Found::Failed), "Failed");
    assert_eq!(seeker.shown(Found::Unsaid), "");
}

#[test]
fn the_arrows_work_once_something_is_found() {
    let mut seeker = Seeker::new();
    assert_eq!(seeker.after_click(Names::next), []);
    seeker.found(None, 0, false);
    assert_eq!(seeker.after_click(Names::previous), []);
    seeker.found(Some(0), 1, false);
    assert_eq!(seeker.after_click(Names::next), [FindEvent::Next]);
    assert_eq!(seeker.after_click(Names::previous), [FindEvent::Previous]);
    // Escape closes it from there too.
    assert_eq!(seeker.after("escape"), [FindEvent::Close]);
    assert_eq!(seeker.after_click(Names::close), [FindEvent::Close]);
}

#[test]
fn it_is_larger_for_a_finger() {
    let size = |window| {
        let mut seeker = Seeker::on(Keyboard::Other, window);
        let bar = seeker.driver.find(&BAR).expect("it is there").size;
        (f32::from(bar.width), f32::from(bar.height))
    };
    assert_eq!(size(WINDOW), (340., 28. + 12. + 2.));
    assert_eq!(size(gpui::size(px(390.), px(800.))), (340., 44. + 12. + 2.));
    assert_eq!(size(gpui::size(px(320.), px(800.))).0, 320.);
}
