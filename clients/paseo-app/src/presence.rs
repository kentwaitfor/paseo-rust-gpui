//! Tells every daemon whether somebody is there. What they are with comes from the screens.

use std::time::Duration;

use gpui::{Context, Entity, Window};
use paseo_network::Client;
use paseo_ui::activity::Active;
use paseo_ui::shell::Shell;

use crate::daemon::Daemons;

/// How often to look whether the user works in another app.
const PAUSE: Duration = Duration::from_secs(5);

/// As in Paseo, a phone app also hides while the system lies over it, and a window counts as seen
/// while another one has the keyboard.
fn is_visible(window: &Window) -> bool {
    match cfg!(target_os = "ios") {
        true => window.is_window_active(),
        false => window.is_visible(),
    }
}

pub(crate) fn follow(shell: &Entity<Shell>, window: &mut Window, cx: &mut Context<Daemons>) {
    cx.subscribe(shell, |daemons, _, _: &Active, _| {
        daemons.each(Client::did_something);
    })
    .detach();
    cx.observe_window_activation(window, |daemons, window, _| {
        if cfg!(target_os = "ios") {
            tell(daemons, window);
        } else if window.is_window_active() {
            daemons.each(Client::did_something);
        }
    })
    .detach();
    let own = cx.weak_entity();
    window
        .observe_window_visibility(move |_, window, cx| {
            let _ = own.update(cx, |daemons, _| tell(daemons, window));
        })
        .detach();
    if idle().is_some() {
        cx.spawn(async move |daemons, cx| {
            loop {
                cx.background_executor().timer(PAUSE).await;
                let Some(idle) = idle() else { continue };
                let told = daemons.update(cx, |daemons: &mut Daemons, _| {
                    daemons.each(|client| client.set_idle(idle));
                });
                if told.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

/// For a new connection.
pub(crate) fn begin(client: &Client, window: &Window) {
    client.set_visible(is_visible(window));
}

fn tell(daemons: &Daemons, window: &Window) {
    let is_visible = is_visible(window);
    daemons.each(|client| client.set_visible(is_visible));
}

/// How long nobody touched the computer. `None` where the app can't know it.
#[cfg(target_os = "macos")]
fn idle() -> Option<Duration> {
    use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};

    // Every kind of input, as Electron asks for it.
    let any = CGEventType(u32::MAX);
    let state = CGEventSourceStateID::CombinedSessionState;
    let seconds = CGEventSource::seconds_since_last_event_type(state, any);
    Duration::try_from_secs_f64(seconds).ok()
}

#[cfg(not(target_os = "macos"))]
fn idle() -> Option<Duration> {
    None
}
