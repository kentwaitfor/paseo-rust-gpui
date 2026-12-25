//! Draws a picker in several states into a folder, light and dark, without opening a window. In a
//! narrow one it is a sheet.
//!
//!   cargo run -p paseo-ui --features driver --example pickers -- <folder>

use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Context, Entity, Keystroke, MouseMoveEvent, PlatformInput, Window, div, point, px, size,
};
use paseo_ui::driver::picture;
use paseo_ui::icon::Icon;
use paseo_ui::names::Name;
use paseo_ui::picker::{Choice, Finds, Opens, Picker};
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};

/// Where the button for the mode is in the original's window of this size.
struct Page {
    picker: Entity<Picker<&'static str>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = div()
            .absolute()
            .left(px(549.039_06))
            .top(px(743.))
            .w(px(111.601_56))
            .h(px(28.))
            .child(self.picker.clone());
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .when(cfg!(target_os = "linux"), |page| {
                page.font_family("Liberation Sans")
            })
            .child(button)
    }
}

#[derive(Clone, Copy)]
enum Act {
    Nothing,
    Hover(f32, f32),
    Keys(&'static str),
}

fn page(act: Act, window: &mut Window, cx: &mut Context<Page>) -> Page {
    let picker = cx.new(|cx| {
        Picker::new(Name::new("modes"), "Mode", Opens::Above, cx)
            .least_width(px(260.))
            .search("Search modes...", Finds::InOrder)
    });
    picker.update(cx, |picker, cx| {
        let modes = [
            ("Load test", Icon::Archive),
            ("Approval test", Icon::Server),
        ];
        let modes = modes.map(|(label, icon)| Choice::new(label, label).icon(icon));
        picker.show(modes.into(), Some("Load test"), cx);
    });
    let opened = picker.clone();
    cx.spawn_in(window, async move |_, cx| {
        let _ = opened.update_in(cx, |picker, window, cx| picker.open(window, cx));
        let timer = cx.background_executor().timer(Duration::from_millis(50));
        timer.await;
        let _ = cx.update(|window, cx| match act {
            Act::Nothing => {}
            Act::Hover(x, y) => {
                let position = point(px(x), px(y));
                let moved = MouseMoveEvent {
                    position,
                    ..MouseMoveEvent::default()
                };
                window.dispatch_event(PlatformInput::MouseMove(moved), cx);
            }
            Act::Keys(keys) => {
                for key in keys.split(' ') {
                    window.dispatch_keystroke(Keystroke::parse(key).expect("a key"), cx);
                }
            }
        });
    })
    .detach();
    Page { picker }
}

fn tabs(window: &mut Window, cx: &mut Context<Page>) -> Page {
    let picker = cx.new(|cx| Picker::new(Name::new("tabs"), "Workspace tabs", Opens::Below, cx));
    picker.update(cx, |picker, cx| {
        let tab = Choice::new("one", "one").icon(Icon::Server);
        picker.show(vec![tab], Some("one"), cx);
        picker.open(window, cx);
    });
    Page { picker }
}

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    for theme in [ThemeName::Light, ThemeName::Dark] {
        for (name, act) in [
            ("open", Act::Nothing),
            ("hover", Act::Hover(700., 715.)),
            ("down", Act::Keys("down")),
            ("typed", Act::Keys("a p p")),
            ("nothing", Act::Keys("z z z")),
        ] {
            let file = folder.join(format!("{name}-{theme:?}-port.png").to_lowercase());
            let area = size(px(1200.), px(800.));
            picture(&file, area, Preference::Always(theme), |window, cx| {
                page(act, window, cx)
            });
        }
        let phone = size(px(390.), px(844.));
        let file = |name: &str| folder.join(format!("{name}-{theme:?}-port.png").to_lowercase());
        let preference = Preference::Always(theme);
        picture(&file("mode"), phone, preference, |window, cx| {
            page(Act::Nothing, window, cx)
        });
        picture(&file("tabs"), phone, preference, tabs);
    }
}
