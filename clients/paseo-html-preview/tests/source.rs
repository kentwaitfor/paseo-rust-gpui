//! Shows what is in a file, for a system without web pages.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Entity, px, size};
use paseo_html_preview::HtmlSource;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;

fn open(html: &'static str) -> (Driver, Entity<HtmlSource>) {
    let made = Rc::new(RefCell::new(None));
    let out = made.clone();
    let area = size(px(800.), px(600.));
    let driver = Driver::open(area, Preference::Auto, move |_, cx| {
        out.replace(Some(cx.entity()));
        HtmlSource::new(html, cx)
    });
    let source = made.take().expect("it was made");
    (driver, source)
}

fn copied(driver: &mut Driver) -> Option<String> {
    let button = Name::new("block-copy-0-0-0");
    let code = Name::new("file-html-preview");
    driver.hover(&code);
    driver.click(&button);
    driver.update(|_, cx| cx.read_from_clipboard()?.text())
}

#[test]
fn a_line_says_why_and_the_file_is_below_it() {
    let (mut driver, source) = open("<p>one</p>");
    let notice = Name::new("file-html-preview-notice");
    assert!(driver.find(&notice).is_some());
    assert_eq!(copied(&mut driver).as_deref(), Some("<p>one</p>"));

    driver.update(|_, cx| source.update(cx, |source, cx| source.show("<p>two</p>", cx)));
    assert_eq!(copied(&mut driver).as_deref(), Some("<p>two</p>"));
}

#[test]
fn nothing_in_the_file_ends_the_block() {
    let html = "<pre>\n```\n# no heading\n`````\n</pre>\n  <b>end</b>";
    let (mut driver, _) = open(html);
    assert_eq!(copied(&mut driver).as_deref(), Some(html));
}
