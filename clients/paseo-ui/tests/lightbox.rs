//! Looks at a large picture as a person would.

use gpui::prelude::*;
use gpui::{
    Context, Entity, Pixels, PlatformInput, ScrollDelta, ScrollEvent, Size, Window, div, point, px,
    size,
};
use paseo_ui::content::Picture;
use paseo_ui::driver::Driver;
use paseo_ui::lightbox::Lightbox;
use paseo_ui::names;
use paseo_ui::theme::Preference;

const WINDOW: Size<Pixels> = size(px(1440.), px(900.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const PICTURE: &[u8] =
    br##"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200"><rect width="300" height="200" fill="#f00"/></svg>"##;

struct Page {
    lightbox: Entity<Lightbox>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.lightbox.clone())
    }
}

struct Viewer {
    driver: Driver,
    lightbox: Entity<Lightbox>,
}

impl Viewer {
    fn open(size: Size<Pixels>) -> Self {
        let mut made = None;
        let driver = Driver::open(size, Preference::Auto, |_, cx| {
            let lightbox = cx.new(|cx| Lightbox::new(cx));
            made = Some(lightbox.clone());
            Page { lightbox }
        });
        let lightbox = made.expect("it was made");
        let mut viewer = Self { driver, lightbox };
        viewer.show();
        viewer
    }

    fn show(&mut self) {
        let lightbox = self.lightbox.clone();
        self.driver.update(|window, cx| {
            let Picture::Ready(picture) = Picture::read(PICTURE.to_vec(), &cx.svg_renderer())
            else {
                panic!("it can be read");
            };
            lightbox.update(cx, |lightbox, cx| lightbox.open(picture, window, cx));
        });
    }

    fn is_open(&mut self) -> bool {
        self.driver.find(&names::LIGHTBOX).is_some()
    }

    fn turn(&mut self, x: f32, y: f32, by: f32) {
        self.driver.update(|window, cx| {
            let event = ScrollEvent {
                position: point(px(x), px(y)),
                delta: ScrollDelta::Pixels(point(px(0.), px(by))),
                ..ScrollEvent::default()
            };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        });
    }

    fn click(&mut self, x: f32, y: f32) {
        self.driver.click_at(point(px(x), px(y)));
    }
}

#[test]
fn it_closes_with_a_key_a_button_or_beside_the_picture() {
    let mut viewer = Viewer::open(WINDOW);
    assert!(viewer.is_open());
    viewer.click(720., 450.);
    assert!(viewer.is_open(), "a press on the picture does nothing");
    // It is 960 wide, in the middle.
    viewer.click(200., 450.);
    assert!(!viewer.is_open());
    viewer.show();
    viewer.driver.press("escape");
    assert!(!viewer.is_open());
    viewer.show();
    viewer.driver.click(&names::LIGHTBOX_CLOSE);
    assert!(!viewer.is_open());
}

#[test]
fn a_larger_picture_reaches_further() {
    let mut viewer = Viewer::open(WINDOW);
    // Three turns make it almost twice as large, and it fills the window.
    for _ in 0..3 {
        viewer.turn(720., 450., 100.);
    }
    viewer.click(200., 450.);
    assert!(viewer.is_open());
    viewer.driver.click(&names::LIGHTBOX_RESET);
    viewer.click(200., 450.);
    assert!(!viewer.is_open());
}

#[test]
fn a_picture_that_was_moved_was_not_pressed() {
    let mut viewer = Viewer::open(WINDOW);
    viewer.driver.drag(&names::LIGHTBOX_PICTURE, 30);
    assert!(viewer.is_open());
    // As the original's web page does it, this also counts beside the picture.
    viewer.click(200., 450.);
    assert!(!viewer.is_open());
}

/// Measured in the original.
#[test]
fn the_buttons_are_in_the_corner() {
    for (window, left, side) in [(WINDOW, 1340., 20.), (PHONE, 194., 44.)] {
        let mut viewer = Viewer::open(window);
        let bar = viewer.driver.find(&names::LIGHTBOX_TOOLBAR);
        let bar = bar.expect("there are buttons");
        assert_eq!(bar.origin, point(px(left), px(8.)));
        let close = viewer.driver.find(&names::LIGHTBOX_CLOSE);
        assert_eq!(close.expect("one closes it").size, size(px(side), px(side)));
    }
}
