//! The app for macOS, Linux, iOS and browsers.

mod adding;
mod archive;
mod background_work;
mod changing;
mod daemon;
mod download;
mod help;
mod host_config;
mod host_lifecycle;
mod hosts;
mod importing;
mod labels;
mod motion;
mod profiles;
mod project_config;
mod settings;
mod setup;
mod storage;
mod workspaces;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, point, px, size,
};
use paseo_ui::device::Device;
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{self, Shell};
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::Storage;

use crate::setup::Guide;

/// A trial: draws one diagram when the app starts and says how it went.
fn try_diagram() {
    let start = jiff::Timestamp::now();
    let source = "flowchart TD\n  A[Start] --> B{Ready?}\n  B -->|Yes| C[Ship]\n  B -->|No| A";
    let drawn = paseo_mermaid::draw(source, true, 720.0, |text, size, _| {
        text.chars().count() as f64 * size * 0.55
    });
    let took = jiff::Timestamp::now().duration_since(start);
    let line = format!("mermaid: {took:?} {:?}", drawn.map(|svg| svg.len()));
    #[cfg(target_family = "wasm")]
    web_sys::console::log_1(&line.into());
    #[cfg(not(target_family = "wasm"))]
    eprintln!("{line}");
}

fn main() {
    #[cfg(not(target_family = "wasm"))]
    try_diagram();
    #[cfg(target_family = "wasm")]
    gpui_platform::web_init();
    try_diagram();
    // The connection to a daemon runs on it. The guard lets GPUI's thread start one.
    #[cfg(not(target_family = "wasm"))]
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("a thread for the network");
    #[cfg(not(target_family = "wasm"))]
    let _guard = runtime.enter();

    #[cfg(not(target_family = "wasm"))]
    application().run(|cx| start(storage::storage(), cx));
    #[cfg(target_family = "wasm")]
    application().run(|cx| {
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
    let options = window_options(cx);
    cx.open_window(options, move |window, cx| {
        #[cfg(target_os = "ios")]
        status_bar(window);
        let shell = cx.new(|cx| {
            motion::follow(window, cx);
            Shell::new(window, cx)
        });
        let settings = settings::follow(&shell, choices.clone(), window, cx);
        let providers = settings.read(cx).providers_for_setup();
        let guide = Guide::new(
            &shell,
            choices.clone(),
            providers,
            storage.clone(),
            window,
            cx,
        );
        let daemons = daemon::connect(&shell, settings, guide, &storage, window, cx);
        help::follow(&shell, &choices, &daemons, window, cx);
        shell
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}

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

/// As the original's desktop app opens a window. Phones and browsers choose the size themselves.
fn window_options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Paseo".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(14.))),
        }),
        app_id: Some("paseo".into()),
        // On Linux, where the app draws its own buttons.
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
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

/// Tells developers something. People who use the app don't see it.
fn say(what: &str) {
    #[cfg(not(target_family = "wasm"))]
    eprintln!("{what}");
    #[cfg(target_family = "wasm")]
    web_sys::console::log_1(&what.into());
}
