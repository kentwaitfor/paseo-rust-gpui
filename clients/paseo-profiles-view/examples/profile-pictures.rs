//! Draws the page with the agent profiles without a window: `profile-pictures <folder>`.

#[path = "../tests/page/sample.rs"]
#[allow(dead_code, reason = "the tests need more of it")]
mod sample;

use std::path::Path;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Pixels, Size, point, px};
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::shell::Shell;
use paseo_ui::theme::{Preference, ThemeName};
use paseo_ui::window_buttons::WindowButtons;

use sample::{DESK, Kept, NARROW, PHONE, Place, WIDE, three};

fn main() {
    let folder = std::env::args().nth(1).expect("a folder");
    let folder = Path::new(&folder);
    let all = [
        ("phone", PHONE, None),
        ("phone-sheet", PHONE, Some(150.)),
        ("narrow-sheet", NARROW, Some(300.)),
        ("desk", DESK, None),
        ("desk-drawer", DESK, Some(250.)),
        ("wide", WIDE, None),
        ("wide-drawer", WIDE, Some(305.)),
    ];
    for (name, size, pressed) in all {
        draw(&folder.join(format!("{name}.png")), size, pressed);
    }
}

fn draw(file: &Path, size: Size<Pixels>, pressed: Option<f32>) {
    let preference = if pressed.is_some() {
        Preference::Auto
    } else {
        Preference::Always(ThemeName::Dark)
    };
    let wait = Step::Wait(Duration::from_secs(1));
    let mut steps = vec![wait; 2];
    if let Some(height) = pressed {
        steps.push(Step::Click(point(size.width * 0.4, px(height)), 1));
        steps.extend([wait; 3]);
    }
    picture_after(&steps, file, size, preference, move |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        shell.start(cx);
        let own = cx.entity();
        window.defer(cx, move |window, cx| {
            let page = sample::page(Kept::new(three()), &own, window, cx);
            let shell = own.downgrade();
            let place = cx.new(|_| Place { page, shell });
            own.update(cx, |own, cx| own.show_in_front(place.into(), window, cx));
        });
        shell
    });
}
