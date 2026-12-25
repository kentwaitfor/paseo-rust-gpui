//! Shows a plugin in a window, inside a small stand-in for the app around it.
//!
//!   plugin-screens <bundle> [<kind>:<id> | composer] [<answers of its server>.json]

use gpui::prelude::*;
use gpui::{Bounds, WindowBounds, WindowOptions, px, size};
use paseo_ui::device::Device;
use paseo_ui::shell;
use paseo_ui::theme::{Preference, ThemeName};
use plugin_screens::desk::{Desk, Place};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let read = |file: String| std::fs::read_to_string(file).expect("a file that can be read");
    let bundle = read(arguments.next().expect("a plugin's bundle"));
    let place = Place::read(&arguments.next().unwrap_or("composer".into()));
    let answers = arguments.next().map(read);
    let answers = answers.map(|text| serde_json::from_str(&text).expect("answers in JSON"));

    gpui_platform::application().run(move |cx| {
        shell::init(Preference::Always(ThemeName::Dark), Device::forgetful(), cx);
        let bounds = Bounds::centered(None, size(px(1100.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let answers = answers.unwrap_or_default();
        cx.open_window(options, |window, cx| {
            cx.new(|cx| Desk::new(bundle, place, answers, window, cx))
        })
        .detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
