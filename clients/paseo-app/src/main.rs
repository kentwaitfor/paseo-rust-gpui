//! The app for macOS, Linux, iOS and browsers.

mod adding;
mod background_work;
mod daemon;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod front;
mod help;
mod host_config;
mod host_lifecycle;
mod hosts;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod links;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod log;
#[cfg(target_os = "macos")]
mod menus;
mod motion;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod notices;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod placement;
mod profiles;
mod project_config;
mod settings;
mod setup;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod signals;
mod storage;
mod workspaces;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Entity, Global, TitlebarOptions, WeakEntity, Window, WindowDecorations,
    WindowOptions, point, px,
};
use paseo_hosts::Direct;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
use paseo_notifications::Destination;
use paseo_settings_view::{Choices, Notices};
use paseo_ui::device::Device;
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{self, Shell};
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::Storage;

use crate::daemon::Daemons;
use crate::hosts::Hosts;
use crate::setup::Guide;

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
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    let links = {
        let (hand_over, links) = tokio::sync::mpsc::unbounded_channel();
        // The app may be closing.
        app.on_open_urls(move |urls| drop(hand_over.send(urls)));
        links
    };
    // macOS keeps the app without a window. A click on it in the Dock asks for one again.
    #[cfg(target_os = "macos")]
    app.on_reopen(|cx| {
        if cx.windows().is_empty()
            && let Some(kept) = cx.try_global::<Kept>().cloned()
        {
            open(kept, cx);
        }
    });
    #[cfg(target_os = "ios")]
    app.run(|cx| start(storage::storage(), cx));
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    app.run(|cx| {
        start(storage::storage(), cx);
        links::follow(links, cx);
    });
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
    let kept = Kept::new(storage, choices, cx);
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    let kept = Kept {
        notices: notices::start(&kept, cx),
        ..kept
    };
    cx.set_global(kept.clone());
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    kept.link.set(links::in_arguments(
        std::env::args_os()
            .skip(1)
            .filter_map(|argument| argument.into_string().ok()),
    ));
    open(kept, cx);
    cx.activate(true);
}

/// What outlives a window.
#[derive(Clone)]
struct Kept {
    storage: Rc<dyn Storage>,
    choices: Entity<Choices>,
    hosts: Entity<Hosts>,
    /// Only a desktop has them.
    notices: Option<Entity<Notices>>,
    windows: Windows,
    /// A link that came before there was a window for it.
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    link: links::Waiting,
}

type Own = (AnyWindowHandle, WeakEntity<Daemons>);

/// The daemons of each window.
#[derive(Clone, Default)]
struct Windows(Rc<RefCell<Vec<Own>>>);

impl Windows {
    fn add(&self, window: AnyWindowHandle, daemons: WeakEntity<Daemons>) {
        let mut all = self.0.borrow_mut();
        all.retain(|(_, daemons)| daemons.upgrade().is_some());
        all.push((window, daemons));
    }

    /// All that are open, the oldest first.
    fn all(&self) -> Vec<(AnyWindowHandle, Entity<Daemons>)> {
        let all = self.0.borrow();
        all.iter()
            .filter_map(|(window, daemons)| Some((*window, daemons.upgrade()?)))
            .collect()
    }

    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    fn open_link(&self, wanted: AnyWindowHandle, to: paseo_content::links::Place, cx: &mut App) {
        let all = self.all();
        let Some((window, daemons)) = all.into_iter().find(|(own, _)| *own == wanted) else {
            return;
        };
        // The window may just be closing.
        let _ = window.update(cx, |_, window, cx| {
            daemons.update(cx, |daemons, cx| daemons.open_link(to, window, cx));
        });
    }

    /// Goes to what a notice is about.
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    fn open(&self, wanted: AnyWindowHandle, opens: Destination, cx: &mut App) {
        let own = self
            .0
            .borrow()
            .iter()
            .find(|(own, _)| *own == wanted)
            .cloned();
        let Some((window, daemons)) = own else { return };
        // The window may just be closing.
        let _ = window.update(cx, |_, window, cx| {
            let _ = daemons.update(cx, |daemons, cx| daemons.open_notified(opens, window, cx));
        });
    }
}

impl Kept {
    fn new(storage: Rc<dyn Storage>, choices: Entity<Choices>, cx: &mut App) -> Self {
        Self {
            hosts: cx.new(|_| Hosts::open(storage.clone())),
            storage,
            choices,
            notices: None,
            windows: Windows::default(),
            #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
            link: links::Waiting::default(),
        }
    }
}

impl Global for Kept {}

fn open(kept: Kept, cx: &mut App) {
    let options = window_options(&*kept.storage, cx);
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    let link = {
        kept.link.window_opens();
        kept.link.clone()
    };
    let window = cx.open_window(options, move |window, cx| {
        #[cfg(target_os = "ios")]
        status_bar(window);
        #[cfg_attr(
            any(target_family = "wasm", target_os = "ios"),
            expect(unused_variables, reason = "only the desktop app opens links")
        )]
        let (shell, daemons) = fill(&kept, daemon::nearest(), window, cx);
        #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
        if let Some(to) = kept.link.window_is_done() {
            // It was only just made.
            let _ = daemons.update(cx, |daemons, cx| daemons.open_link(to, window, cx));
        }
        shell.update(cx, |_, cx| {
            motion::follow(window, cx);
            #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
            placement::follow(kept.storage.clone(), window, cx);
        });
        shell
    });
    cx.spawn(async move |_| {
        if let Err(why) = window.await {
            say(&format!("A window did not open: {why}"));
            #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
            link.window_is_done();
        }
    })
    .detach();
}

/// Everything in a window. It ends with the window, and so do its connections.
fn fill(
    kept: &Kept,
    near: Option<Direct>,
    window: &mut Window,
    cx: &mut App,
) -> (Entity<Shell>, WeakEntity<Daemons>) {
    let Kept {
        storage, choices, ..
    } = kept.clone();
    let shell = cx.new(|cx| Shell::new(window, cx));
    let settings = settings::follow(&shell, choices.clone(), window, cx);
    if let Some(notices) = kept.notices.clone() {
        settings.update(cx, |settings, cx| settings.set_notices(notices, cx));
    }
    let providers = settings.read(cx).providers_for_setup();
    let guide = Guide::new(&shell, choices.clone(), providers, storage, window, cx);
    let daemons = daemon::connect(&shell, settings, guide, kept, near, window, cx);
    help::follow(&shell, &choices, &daemons, window, cx);
    kept.windows
        .add(window.window_handle(), daemons.downgrade());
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

    use gpui::TestAppContext;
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
