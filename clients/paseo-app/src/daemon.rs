//! The daemon that the app connects to when it starts.

use gpui::{App, WeakEntity};
use paseo_client::address::Address;
use paseo_client::connection::State;
use paseo_client::hello::{ClientId, Introduction};
use paseo_network::{Client, News};
use paseo_protocol::WSClientType;
use paseo_ui::shell::Shell;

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

fn introduction() -> Introduction {
    // Paseo keeps its id. This one can't store anything yet, so it is new at every start.
    let id = format!("cid_{}", uuid::Uuid::new_v4().simple());
    let id = ClientId::new(&id).expect("not empty");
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
pub(crate) fn connect(shell: WeakEntity<Shell>, cx: &App) {
    let Some(address) = address() else {
        say("There is no daemon to connect to.");
        return;
    };
    let client = Client::start(address, introduction());
    let mut news = client.follow();
    client.came_to_front();
    cx.spawn(async move |cx| {
        while let Some(news) = news.recv().await {
            match news {
                News::State(state) => {
                    if state == State::Connected {
                        // There may be no window any more.
                        let _ = shell.update(cx, |shell, cx| shell.start(cx));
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
