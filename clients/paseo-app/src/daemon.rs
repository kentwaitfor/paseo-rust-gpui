//! The daemon that the app connects to when it starts.

use gpui::{App, Entity, Window};
use paseo_client::address::Address;
use paseo_client::connection::State;
use paseo_client::hello::{ClientId, Introduction};
use paseo_network::{Client, News};
use paseo_protocol::WSClientType;
use paseo_ui::shell::Shell;
use paseo_ui::storage::Storage;

use crate::say;

/// A page connects to the daemon that it came from.
#[cfg(target_family = "wasm")]
fn address() -> Option<Address> {
    let page = web_sys::window()?.location();
    let scheme = match page.protocol().ok()?.as_str() {
        "https:" => "wss",
        _ => "ws",
    };
    format!("{scheme}://{}/ws", page.host().ok()?).parse().ok()
}

/// The port's own daemon on this machine, or what `PASEO_LOCAL_DAEMON` names, such as
/// `127.0.0.1:6869`.
#[cfg(not(target_family = "wasm"))]
fn address() -> Option<Address> {
    let place = std::env::var("PASEO_LOCAL_DAEMON").unwrap_or_else(|_| "127.0.0.1:6869".into());
    format!("ws://{place}/ws").parse().ok()
}

const CLIENT_ID: &str = "@paseo:client-id-v1";

/// A daemon knows the app by it after a new start. As Paseo's, it is made once and then kept.
fn client_id(storage: &dyn Storage) -> ClientId {
    let kept = storage.read(CLIENT_ID).and_then(|id| ClientId::new(&id));
    kept.unwrap_or_else(|| {
        let id = format!("cid_{}", uuid::Uuid::new_v4().simple());
        storage.write(CLIENT_ID, &id);
        ClientId::new(&id).expect("not empty")
    })
}

fn introduction(storage: &dyn Storage) -> Introduction {
    let id = client_id(storage);
    let kind = if cfg!(target_os = "ios") {
        WSClientType::Mobile
    } else {
        WSClientType::Browser
    };
    let mut introduction = Introduction::new(id, kind);
    introduction.app_version = Some(env!("CARGO_PKG_VERSION").into());
    introduction
}

/// Connects, and stays connected while the app runs. The shell shows the logo until the first time.
pub(crate) fn connect(
    shell: &Entity<Shell>,
    storage: &dyn Storage,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(address) = address() else {
        say("There is no daemon to connect to.");
        return;
    };
    let client = Client::start(address, introduction(storage));
    let mut news = client.follow();
    client.came_to_front();
    // A connection may have died unnoticed while nobody looked.
    let returning = client.clone();
    shell.update(cx, |_, cx| {
        cx.observe_window_activation(window, move |_, window, _| {
            if window.is_window_active() {
                returning.came_to_front();
            }
        })
        .detach();
    });
    let shell = shell.downgrade();
    cx.spawn(async move |cx| {
        while let Some(news) = news.recv().await {
            match news {
                News::State(state) => {
                    if state == State::Connected {
                        // There may be no window any more.
                        let _ = shell.update(cx, |shell, cx| shell.start(cx));
                    }
                    // It goes on trying, and leaves the welcome behind when it connects.
                    if matches!(state, State::Disconnected { .. }) {
                        let _ = shell.update(cx, |shell, cx| shell.welcome(cx));
                    }
                    let server = client.status().server;
                    let version = server.and_then(|server| server.version.clone());
                    say(&format!(
                        "Daemon {}: {state:?}",
                        version.unwrap_or_default()
                    ));
                }
                News::Unreadable(what) => say(&what),
                News::Message(_) | News::Bytes(_) => {}
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use paseo_ui::storage::Memory;

    use super::*;

    #[test]
    fn the_id_stays_after_a_new_start() {
        let storage = Memory::default();
        let first = client_id(&storage);
        assert_eq!(client_id(&storage), first);
        storage.write(CLIENT_ID, " ");
        assert_ne!(client_id(&storage), first);
    }
}
