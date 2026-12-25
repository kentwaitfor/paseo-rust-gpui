//! The windows of the app. Each one has its own connections and shows its own workspace. What the
//! app keeps, all of them share.

#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
use gpui::actions;
use gpui::prelude::*;
use gpui::{
    App, Entity, TitlebarOptions, WeakEntity, Window, WindowDecorations, WindowOptions, point, px,
};
use paseo_ui::shell::Shell;
use paseo_ui::storage::Storage;

use crate::daemon::{self, Daemons};
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
use crate::placement;
use crate::setup::Guide;
use crate::{Kept, help, motion, settings};

#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
actions!(windows, [NewWindow]);

/// Where a window opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// Where the last one was. As in Paseo, only such a window is remembered.
    Last,
    /// Beside the one in front, in the usual size.
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    Beside,
}

#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
pub(crate) fn init(cx: &mut App) {
    // On macOS, the menu has the key.
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([gpui::KeyBinding::new("ctrl-shift-n", NewWindow, None)]);
    cx.on_action(|_: &NewWindow, cx| {
        // The window in front is busy with the action until then.
        cx.defer(|cx| {
            if let Some(kept) = cx.try_global::<Kept>().cloned() {
                open(kept, Place::Beside, cx);
            }
        });
    });
}

/// Opens a window of the app.
pub(crate) fn open(kept: Kept, place: Place, cx: &mut App) {
    let options = options(&*kept.storage, place, cx);
    cx.open_window(options, move |window, cx| {
        #[cfg(target_os = "ios")]
        crate::status_bar(window);
        let (shell, _) = fill(&kept, window, cx);
        shell.update(cx, |_, cx| {
            motion::follow(window, cx);
            #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
            if place == Place::Last {
                placement::follow(kept.storage.clone(), window, cx);
            }
        });
        shell
    })
    .detach_and_log_err(cx);
}

/// Everything in a window. It ends with the window, and so do its connections.
fn fill(kept: &Kept, window: &mut Window, cx: &mut App) -> (Entity<Shell>, WeakEntity<Daemons>) {
    let Kept {
        storage, choices, ..
    } = kept.clone();
    let shell = cx.new(|cx| Shell::new(window, cx));
    let guide = Guide::new(&shell, choices.clone(), storage, window, cx);
    let settings = settings::follow(&shell, choices.clone(), window, cx);
    let daemons = daemon::connect(&shell, settings, guide, kept, window, cx);
    help::follow(&shell, &choices, &daemons, window, cx);
    (shell, daemons.downgrade())
}

/// As the original's desktop app opens a window. Phones and browsers choose the size themselves.
#[cfg_attr(
    any(target_family = "wasm", target_os = "ios"),
    expect(unused_variables, reason = "there is one place for the window")
)]
fn options(storage: &dyn Storage, place: Place, cx: &mut App) -> WindowOptions {
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    let (bounds, display_id) = match place {
        Place::Last => placement::find(storage, cx),
        Place::Beside => placement::beside(cx),
    };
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

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::OnceCell;

    use gpui::{AnyWindowHandle, TestAppContext};
    use paseo_ui::theme::Preference;

    use paseo_ui::device::Device;
    use paseo_ui::shell;
    use std::rc::Rc;

    use super::*;

    /// All that is there before the first window. It keeps nothing.
    pub(crate) fn start(app: &mut TestAppContext) -> Kept {
        app.update(|cx| {
            let device = Device::forgetful();
            let storage = device.storage.clone();
            shell::init(Preference::Auto, device, cx);
            paseo_screens::init(cx);
            let choices = settings::load(&storage, cx);
            Kept::new(storage, choices, None, cx)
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
                let (shell, daemons) = fill(&kept, window, cx);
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
    #[test]
    fn there_can_be_more_than_one() {
        let mut app = TestAppContext::single();
        let kept = start(&mut app);
        app.update(|cx| {
            init(cx);
            cx.set_global(kept);
            cx.dispatch_action(&NewWindow);
        });
        app.run_until_parked();
        assert_eq!(app.windows().len(), 1);
        app.dispatch_action(app.windows()[0], NewWindow);
        app.run_until_parked();
        assert_eq!(app.windows().len(), 2);
    }
}
