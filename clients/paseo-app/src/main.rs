//! The app for macOS, Linux, iOS and browsers.

mod adding;
mod background_work;
mod changing;
mod daemon;
mod help;
mod host_config;
mod host_lifecycle;
mod hosts;
mod importing;
mod labels;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod log;
#[cfg(target_os = "macos")]
mod menus;
mod motion;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod placement;
mod profiles;
mod project_config;
mod settings;
mod setup;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod signals;
mod storage;
mod windows;
mod workspaces;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Entity, Global};
use paseo_hosts::Direct;
use paseo_settings_view::Choices;
use paseo_ui::device::Device;
use paseo_ui::pointer::Pointer;
use paseo_ui::shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::Storage;

use crate::hosts::Hosts;
use crate::windows::Place;

fn main() {
    #[cfg(target_family = "wasm")]
    gpui_platform::web_init();
    // The connection to a daemon runs on it. The guard lets GPUI's thread start one.
    #[cfg(not(target_family = "wasm"))]
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("a thread for the network");
    #[cfg(not(target_family = "wasm"))]
    let _guard = runtime.enter();

    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    if let Some(folder) = storage::folder() {
        log::start(&folder);
    }

    let app = application();
    // macOS keeps the app without a window. A click on it in the Dock asks for one again.
    #[cfg(target_os = "macos")]
    app.on_reopen(|cx| {
        if cx.windows().is_empty()
            && let Some(kept) = cx.try_global::<Kept>().cloned()
        {
            windows::open(kept, Place::Last, cx);
        }
    });
    #[cfg(not(target_family = "wasm"))]
    app.run(|cx| start(storage::storage(), cx));
    #[cfg(target_family = "wasm")]
    app.run(|cx| {
        cx.spawn(async |cx| {
            let storage = storage::storage().await;
            cx.update(|cx| start(storage, cx));
        })
        .detach();
    });
}

fn start(storage: Rc<dyn Storage>, cx: &mut App) {
    let device = Device {
        keyboard: keyboard(),
        pointer: pointer(),
        storage: storage.clone(),
    };
    let choices = settings::load(&storage, cx);
    shell::init(choices.read(cx).preference(), device, cx);
    choices.update(cx, |choices, cx| choices.set_look(cx));
    paseo_screens::init(cx);
    settings::tell_screens(&choices, cx);
    #[cfg(target_os = "macos")]
    menus::init(cx);
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    signals::follow(cx);
    let kept = Kept::new(storage, choices, daemon::nearest(), cx);
    cx.set_global(kept.clone());
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    windows::init(cx);
    windows::open(kept, Place::Last, cx);
    cx.activate(true);
}

/// What outlives a window.
#[derive(Clone)]
struct Kept {
    storage: Rc<dyn Storage>,
    choices: Entity<Choices>,
    hosts: Entity<Hosts>,
    /// Where a daemon may be that the app doesn't know yet.
    near: Option<Direct>,
}

impl Kept {
    fn new(
        storage: Rc<dyn Storage>,
        choices: Entity<Choices>,
        near: Option<Direct>,
        cx: &mut App,
    ) -> Self {
        Self {
            hosts: cx.new(|_| Hosts::open(storage.clone())),
            storage,
            choices,
            near,
        }
    }
}

impl Global for Kept {}

#[cfg(not(target_family = "wasm"))]
fn application() -> gpui::Application {
    gpui_platform::application()
}

/// The browser draws the characters that the app's font doesn't have, if GPUI lets it.
#[cfg(target_family = "wasm")]
fn application() -> gpui::Application {
    use gpui_platform_web::{CanvasFontFallback, WebBackendPreference, WebPlatform};

    gpui::Application::with_platform(std::rc::Rc::new(
        WebPlatform::new_with_backend_and_font_fallback(
            true,
            WebBackendPreference::Auto,
            CanvasFontFallback::EmojiAndCjk,
        ),
    ))
}

#[cfg(not(target_family = "wasm"))]
fn keyboard() -> Keyboard {
    Keyboard::NATIVE
}

/// The browser only tells what system it runs on.
#[cfg(target_family = "wasm")]
fn keyboard() -> Keyboard {
    let system = web_sys::window()
        .and_then(|window| window.navigator().user_agent().ok())
        .unwrap_or_default();
    let is_mac = ["Macintosh", "Mac OS", "iPhone", "iPad", "iPod"]
        .iter()
        .any(|name| system.contains(name));
    if is_mac {
        Keyboard::Mac
    } else {
        Keyboard::Other
    }
}

#[cfg(not(target_family = "wasm"))]
fn pointer() -> Pointer {
    Pointer::NATIVE
}

#[cfg(target_family = "wasm")]
fn pointer() -> Pointer {
    let has_mouse = web_sys::window()
        .and_then(|window| {
            window
                .match_media("(hover: hover) and (pointer: fine)")
                .ok()?
        })
        .is_some_and(|query| query.matches());
    if has_mouse {
        Pointer::Mouse
    } else {
        Pointer::Finger
    }
}

/// Keeps the clock and the battery readable. As in the original, they go with the system's colors.
#[cfg(target_os = "ios")]
fn status_bar(window: &mut gpui::Window) {
    use gpui::WindowAppearance::{Dark, VibrantDark};
    use gpui_platform_ios::{StatusBarContentStyle, ios::set_status_bar_style};

    let follow = |window: &mut gpui::Window| {
        set_status_bar_style(match window.appearance() {
            Dark | VibrantDark => StatusBarContentStyle::Light,
            _ => StatusBarContentStyle::Dark,
        });
    };
    follow(window);
    window
        .observe_window_appearance(move |window, _| follow(window))
        .detach();
}

/// Tells developers something. People who use the app only see it in the log and the report about
/// the app, so it says nothing that somebody wrote and no secret.
fn say(what: &str) {
    say_aside(what);
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    log::write(what);
}

/// What may hold parts of a message does not go into the log.
fn say_aside(what: &str) {
    #[cfg(not(target_family = "wasm"))]
    eprintln!("{what}");
    #[cfg(target_family = "wasm")]
    web_sys::console::log_1(&what.into());
}
