//! A window with a page of Chromium in it.
//!
//! `browser-window <browser's program> <folder for its data> <address>`
//!
//! For tests it also takes [`Ask`]s from its standard input, which go to the browser as they are, and it writes what
//! the browser tells and what it measures to its standard output.

mod browser;
mod view;

use std::io;
use std::path::PathBuf;

use browser_link::{Ask, receive};
use gpui::{AppContext as _, Bounds, WindowBounds, WindowOptions, px, size};

use crate::view::PageView;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [program, profile, address] = arguments.as_slice() else {
        eprintln!("browser-window <browser's program> <folder for its data> <address>");
        std::process::exit(2);
    };
    let (program, profile, address) = (
        PathBuf::from(program),
        PathBuf::from(profile),
        address.clone(),
    );
    let (sender, asks) = async_channel::unbounded();
    std::thread::spawn(move || {
        for ask in receive::<Ask>(io::stdin().lock()) {
            match ask {
                Ok(ask) => {
                    if sender.send_blocking(ask).is_err() {
                        break;
                    }
                }
                Err(error) => eprintln!("not understood: {error}"),
            }
        }
    });
    gpui_platform::application().run(move |cx| {
        let bounds = Bounds::centered(None, size(px(1200.), px(800. + view::BAR)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            if let Some(card) = window.gpu_specs() {
                let json = serde_json::json!({
                    "type": "graphics", "name": card.device_name, "driver": card.driver_info,
                    "software": card.is_software_emulated,
                });
                println!("{json}");
            }
            cx.new(|cx| PageView::new(program, profile, address, asks, window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opened.await {
                eprintln!("no window: {error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
