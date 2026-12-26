//! The app for macOS, Linux, iOS and browsers.

mod adding;
mod archive;
mod background_work;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod browser;
mod changing;
mod daemon;
mod diagrams;
mod download;
mod help;
mod host_config;
mod host_lifecycle;
mod hosts;
mod icons;
mod importing;
mod labels;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod local_daemon;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod log;
#[cfg(target_os = "macos")]
mod menus;
mod motion;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod placement;
mod presence;
mod profiles;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod programs;
mod project_config;
mod settings;
mod setup;
mod setups;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod signals;
mod storage;
mod usage;
mod workspaces;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Entity, Global, TitlebarOptions, WeakEntity, Window, WindowDecorations, WindowOptions,
    point, px,
};
use paseo_hosts::Connection;
use paseo_network::Shelf;
use paseo_settings_view::Choices;
use paseo_ui::device::Device;
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{self, Shell};
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::Storage;

use crate::daemon::Daemons;
use crate::hosts::Hosts;
use crate::setup::Guide;

fn main() {
    // The user's shell starts the app for this, and wants nothing else of it.
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    if paseo_shell_environment::print_if_asked() {
        return;
    }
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
            open(kept, cx);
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
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    browser::offer(cx);
    diagrams::init(cx);
    settings::tell_screens(&choices, cx);
    #[cfg(target_os = "macos")]
    menus::init(cx);
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    signals::follow(cx);
    let mut kept = Kept::new(storage, choices, cx);
    kept.shelf = storage::shelf(kept.hosts.read(cx).ids());
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    {
        kept.local = local_daemon::find(&kept.hosts, &kept.choices, cx);
        if let Some(local) = &kept.local {
            local.update(cx, local_daemon::Local::start_if_wanted);
        }
    }
    cx.set_global(kept.clone());
    open(kept, cx);
    cx.activate(true);
}

/// What outlives a window.
#[derive(Clone)]
struct Kept {
    storage: Rc<dyn Storage>,
    choices: Entity<Choices>,
    hosts: Entity<Hosts>,
    /// What the hosts told before. `None` if nothing can be kept.
    shelf: Option<Shelf>,
    /// The daemon that the app starts, if it has one.
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    local: Option<Entity<local_daemon::Local>>,
}

impl Kept {
    fn new(storage: Rc<dyn Storage>, choices: Entity<Choices>, cx: &mut App) -> Self {
        Self {
            hosts: cx.new(|_| Hosts::open(storage.clone())),
            shelf: None,
            #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
            local: None,
            storage,
            choices,
        }
    }
}

impl Global for Kept {}

fn open(kept: Kept, cx: &mut App) {
    let options = window_options(&*kept.storage, cx);
    cx.open_window(options, move |window, cx| {
        #[cfg(target_os = "ios")]
        status_bar(window);
        let (shell, _) = fill(&kept, daemon::nearest(&kept), window, cx);
        shell.update(cx, |_, cx| {
            motion::follow(window, cx);
            #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
            placement::follow(kept.storage.clone(), window, cx);
        });
        shell
    })
    .detach_and_log_err(cx);
}

/// Everything in a window. It ends with the window, and so do its connections.
fn fill(
    kept: &Kept,
    near: Option<Connection>,
    window: &mut Window,
    cx: &mut App,
) -> (Entity<Shell>, WeakEntity<Daemons>) {
    let Kept {
        storage, choices, ..
    } = kept.clone();
    let shell = cx.new(|cx| Shell::new(window, cx));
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
    let daemons = daemon::connect(&shell, settings.clone(), guide, kept, near, window, cx);
    usage::follow(&shell, &choices, &daemons, &settings, &storage, window, cx);
    help::follow(&shell, &choices, &daemons, window, cx);
    (shell, daemons.downgrade())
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
    .with_assets(paseo_ui::font::PageFonts)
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
#[cfg_attr(
    any(target_family = "wasm", target_os = "ios"),
    expect(unused_variables, reason = "there is one place for the window")
)]
fn window_options(storage: &dyn Storage, cx: &App) -> WindowOptions {
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    let (bounds, display_id) = placement::find(storage, cx);
    #[cfg(any(target_family = "wasm", target_os = "ios"))]
    let (bounds, display_id) = (
        gpui::WindowBounds::centered(None, gpui::size(px(1200.), px(800.)), cx),
        None,
    );
    WindowOptions {
        window_bounds: Some(bounds),
        display_id,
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

#[cfg(test)]
mod tests {
    use std::cell::OnceCell;

    use gpui::{AnyWindowHandle, TestAppContext};
    use paseo_ui::theme::Preference;

    use super::*;

    /// All that is there before the first window. It keeps nothing.
    pub(crate) fn start(app: &mut TestAppContext) -> Kept {
        app.update(|cx| {
            let device = Device::forgetful();
            let storage = device.storage.clone();
            shell::init(Preference::Auto, device, cx);
            paseo_screens::init(cx);
            let choices = settings::load(&storage, cx);
            Kept::new(storage, choices, cx)
        })
    }

    /// A window that looks for no daemon beside those that are kept.
    pub(crate) fn open(
        kept: &Kept,
        app: &mut TestAppContext,
    ) -> (AnyWindowHandle, WeakEntity<Daemons>) {
        let (kept, seen) = (kept.clone(), Rc::new(OnceCell::new()));
        let filled = seen.clone();
        app.update(|cx| {
            cx.open_window(WindowOptions::default(), move |window, cx| {
                let (shell, daemons) = fill(&kept, None, window, cx);
                let _ = filled.set((window.window_handle(), daemons));
                shell
            })
            .detach();
        });
        app.run_until_parked();
        seen.get().expect("a window").clone()
    }

    /// On macOS the app goes on without a window, and may open another one.
    #[test]
    fn a_closed_window_ends_its_connections() {
        let mut app = TestAppContext::single();
        let kept = start(&mut app);
        for _ in 0..2 {
            let (opened, daemons) = open(&kept, &mut app);
            assert!(daemons.upgrade().is_some());
            app.update_window(opened, |_, window, _| window.remove_window())
                .expect("it is open");
            app.run_until_parked();
            assert!(app.windows().is_empty());
            assert!(daemons.upgrade().is_none(), "it is still connected");
        }
    }
}
