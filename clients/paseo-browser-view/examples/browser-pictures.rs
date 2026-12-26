//! Saves pictures of a browser tab, without a page, a window or Chromium.
//!
//!   cargo run -p paseo-browser-view --example browser-pictures -- <folder>

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use async_channel::unbounded;
use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, point, px, size};
use paseo_browser::{BrowserId, Engine, Told, Viewport};
use paseo_browser_link::{Ask, PageId, PageTell, Tell};
use paseo_browser_view::{BrowserPane, BrowserTabs, Start};
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::theme::{Preference, ThemeName};

/// The font of the original on Linux without fonts of its own.
const UI: &str = "Liberation Sans";

struct Nobody;

impl Engine for Nobody {
    fn ask(&mut self, _: &Ask) {}
}

struct Shown(Entity<BrowserPane>);

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().font_family(UI).child(self.0.clone())
    }
}

/// The program tells this right after its start.
fn telling(tells: Vec<PageTell>) -> Start {
    Box::new(move || {
        let (sender, told) = unbounded();
        for tell in tells.clone() {
            let tell = Tell::Page {
                page: PageId(1),
                tell,
            };
            sender
                .send_blocking(Told::Said(tell))
                .expect("the other end is here");
        }
        // It would end otherwise.
        std::mem::forget(sender);
        Ok((Box::new(Nobody) as Box<dyn Engine>, told))
    })
}

struct Case {
    name: &'static str,
    address: Option<&'static str>,
    start: Option<Start>,
    viewport: Viewport,
    /// Where the pointer goes, and whether it presses there.
    at: Option<(f32, bool)>,
}

fn cases() -> Vec<Case> {
    let address = "https://example.com/a/page?with=words";
    let plain = |name| Case {
        name,
        address: Some(address),
        start: Some(telling(vec![PageTell::Loading {
            loading: false,
            back: true,
            forward: false,
        }])),
        viewport: Viewport::Responsive,
        at: None,
    };
    let failed = PageTell::LoadFailed {
        address: address.into(),
        reason: "ERR_NAME_NOT_RESOLVED".into(),
    };
    vec![
        plain("plain"),
        Case {
            address: None,
            ..plain("blank")
        },
        Case {
            start: Some(telling(vec![failed])),
            ..plain("failed")
        },
        Case {
            viewport: Viewport::Fixed {
                width: 375,
                height: 667,
            },
            ..plain("phone")
        },
        Case {
            at: Some((22., false)),
            ..plain("tooltip")
        },
        Case {
            at: Some((778., true)),
            ..plain("devices")
        },
        Case {
            start: Some(Box::new(|| Err(io::ErrorKind::NotFound.into()))),
            ..plain("missing")
        },
        Case {
            start: None,
            ..plain("web")
        },
    ]
}

fn main() {
    let folder: PathBuf = std::env::args_os()
        .nth(1)
        .expect("say where the pictures go")
        .into();
    std::fs::create_dir_all(&folder).expect("a folder for the pictures");
    for (theme, theme_name) in [(ThemeName::Light, "light"), (ThemeName::Dark, "dark")] {
        for case in cases() {
            let mut steps = vec![Step::Wait(Duration::from_millis(100))];
            if let Some((x, presses)) = case.at {
                let at = point(px(x), px(18.));
                steps.push(Step::MoveTo(at));
                if presses {
                    steps.push(Step::Click(at, 1));
                }
            }
            steps.push(Step::Wait(Duration::from_secs(1)));
            let file = folder.join(format!("{}-{theme_name}.png", case.name));
            let preference = Preference::Always(theme);
            picture_after(
                &steps,
                &file,
                size(px(800.), px(500.)),
                preference,
                move |window, cx| {
                    let id = BrowserId("tab".into());
                    let tabs = cx.new(|cx| {
                        let mut tabs = BrowserTabs::new(case.start, cx);
                        tabs.open(id.clone(), case.address, 0, cx);
                        tabs.resize(&id, case.viewport, cx);
                        tabs
                    });
                    Shown(cx.new(|cx| BrowserPane::new(tabs, id, window, cx)))
                },
            );
        }
    }
}
