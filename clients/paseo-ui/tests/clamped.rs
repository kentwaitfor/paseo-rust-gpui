//! Texts with room for a few lines.

use gpui::prelude::*;
use gpui::{Context, Pixels, Render, SharedString, Window, div, px, size};
use paseo_ui::clamped::clamped;
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::Preference;

const TEXT: Name = Name::new("text");

struct Page(SharedString);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let text = div().named(TEXT).w_full().line_height(px(20.));
        div()
            .w(px(200.))
            .child(text.child(clamped(self.0.clone(), 2)))
    }
}

fn height(text: &str) -> Pixels {
    let page = Page(text.to_owned().into());
    let area = size(px(400.), px(400.));
    let mut driver = Driver::open(area, Preference::Auto, |_, _| page);
    driver.find(&TEXT).expect("a text").size.height
}

#[test]
fn a_text_is_as_high_as_its_lines_up_to_the_most() {
    assert_eq!(height("short"), px(20.));
    assert_eq!(height("two\nlines"), px(40.));
    assert_eq!(height("and\nnow\nthree"), px(40.));
    let words = "words ".repeat(8);
    assert_eq!(height(&words), px(40.));
    assert_eq!(height(&words.repeat(9)), px(40.));
    assert_eq!(height(&"W".repeat(200)), px(40.));
}
