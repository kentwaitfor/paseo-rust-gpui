//! How high lines are in the font that the person chose, with the fonts of this machine.
//!
//! It has a `main` of its own, because macOS only gives its fonts to the first thread.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{Context, HeadlessAppContext, Window, div, font, px, size};
use paseo_ui::device::Device;
use paseo_ui::font::{choose, interface, line_height};
use paseo_ui::shell;
use paseo_ui::theme::Preference;

struct Page;

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn main() {
    let fonts = gpui_platform::current_platform(true).text_system();
    let mut app = HeadlessAppContext::with_platform(fonts, Arc::new(()), || Ok(None));
    app.update(|cx| shell::init(Preference::Auto, Device::forgetful(), cx));
    let window = app
        .open_window(size(px(400.), px(300.)), |_, cx| cx.new(|_| Page))
        .expect("a window that is never shown");
    app.update_window(window.into(), |_, window, cx| {
        for family in cx.text_system().all_font_names() {
            choose(std::slice::from_ref(&family), &[], cx);
            let texts = cx.text_system();
            let font = texts.resolve_font(&font(interface(cx)));
            let letters = texts.ascent(font, px(200.)) + texts.descent(font, px(200.)).abs();
            let off = line_height(px(200.), window) - letters;
            assert!(off.abs() <= px(1.), "{family} is off by {off}");
        }
    })
    .expect("the window is open");
}
