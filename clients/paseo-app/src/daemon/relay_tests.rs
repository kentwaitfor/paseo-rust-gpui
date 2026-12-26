//! Pairs with a daemon behind a relay, both made up and on this machine.

use std::thread;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use gpui::{AppContext, ClipboardItem, Modifiers, TestAppContext, VisualTestContext};
use paseo_hosts::Connection;
use paseo_hosts_view::names;
use paseo_relay::{Channel, DaemonKeys, Frame, Received};
use paseo_ui::names::{Name, SHEET_CLOSE};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

use crate::Kept;

const SECRET: &str = "made-up";

fn keys() -> DaemonKeys {
    DaemonKeys::read("AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=").unwrap()
}

fn link(port: u16) -> String {
    let key = keys().public().write();
    let key = key.replace('+', "%2B").replace('=', "%3D");
    format!("relay://127.0.0.1:{port}/srv_test?key={key}&ssl=false")
}

/// Lets in whoever knows the password.
async fn serve(listener: TcpListener) {
    while let Ok((stream, _)) = listener.accept().await {
        tokio::spawn(async move {
            let mut socket = accept_async(stream).await.unwrap();
            let mut channel: Option<Channel> = None;
            while let Some(Ok(message)) = socket.next().await {
                let (Some(channel), Message::Binary(sealed)) = (&mut channel, &message) else {
                    let Message::Text(hello) = message else {
                        return;
                    };
                    let random = |bytes: &mut [u8]| getrandom::fill(bytes).unwrap();
                    let hello = Frame::Text(hello.to_string());
                    let (made, ready) = paseo_relay::accept(&keys(), &hello, random).unwrap();
                    socket.send(Message::text(ready)).await.unwrap();
                    channel = Some(made);
                    continue;
                };
                let opened = channel.open(&Frame::Binary(sealed.to_vec())).unwrap();
                let Received::Message(Frame::Text(text)) = opened else {
                    continue;
                };
                let message: Value = serde_json::from_str(&text).unwrap();
                if message["type"] != "hello" {
                    continue;
                }
                if message["auth"]["password"] != SECRET {
                    let why = CloseFrame {
                        code: 4001.into(),
                        reason: "Password required".into(),
                    };
                    let _ = socket.close(Some(why)).await;
                    return;
                }
                let payload = json!({
                    "status": "server_info",
                    "serverId": "srv_test",
                    "hostname": "Box",
                    "features": {},
                });
                let message = json!({ "type": "status", "payload": payload });
                let info = json!({ "type": "session", "message": message }).to_string();
                let Ok(Frame::Binary(sealed)) = channel.seal(&Frame::Text(info)) else {
                    panic!("the client takes bytes");
                };
                socket.send(Message::binary(sealed)).await.unwrap();
            }
        });
    }
}

struct App {
    window: VisualTestContext,
    kept: Kept,
}

impl App {
    fn open() -> Self {
        let mut app = TestAppContext::single();
        let kept = crate::tests::start(&mut app);
        let (window, daemons) = crate::tests::open(&kept, &mut app);
        app.update_window(window, |_, window, cx| {
            window.activate_window();
            daemons
                .update(cx, |daemons, cx| daemons.ask_for_link(window, cx))
                .unwrap();
        })
        .unwrap();
        let window = VisualTestContext::from_window(window, &app);
        let mut app = Self { window, kept };
        app.until(|app| app.has(&names::LINK));
        app
    }

    fn has(&mut self, name: &Name) -> bool {
        let name: &'static str = name.as_str().to_owned().leak();
        self.window.debug_bounds(name).is_some()
    }

    /// The connections are real, so it takes real time.
    #[track_caller]
    fn until(&mut self, is_there: impl Fn(&mut Self) -> bool) {
        for _ in 0..1000 {
            self.window
                .executor()
                .advance_clock(Duration::from_millis(16));
            self.window.run_until_parked();
            self.window.update(|window, _| window.refresh());
            if is_there(self) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("it did not come");
    }

    fn click(&mut self, name: &Name) {
        self.until(|app| app.has(name));
        let found: &'static str = name.as_str().to_owned().leak();
        let place = self.window.debug_bounds(found).unwrap().center();
        self.window.simulate_click(place, Modifiers::default());
    }

    fn paste(&mut self, text: String) {
        self.click(&Name::of(names::LINK.as_str(), "container"));
        self.window
            .write_to_clipboard(ClipboardItem::new_string(text));
        let keys = if cfg!(target_os = "macos") {
            "cmd-a cmd-v"
        } else {
            "ctrl-a ctrl-v"
        };
        self.window.simulate_keystrokes(keys);
    }

    fn count(&mut self) -> usize {
        let hosts = &self.kept.hosts;
        self.window.read(|cx| hosts.read(cx).all().len())
    }
}

#[test]
fn a_link_is_followed_once_the_user_trusts_it() {
    let network = tokio::runtime::Runtime::new().unwrap();
    let _guard = network.enter();
    let listener = network.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    network.spawn(serve(listener));

    let mut app = App::open();
    app.paste(link(port));
    // Whoever doesn't agree is back at the form, and nothing was asked of the daemon.
    for no in [names::TRUST_CANCEL, SHEET_CLOSE] {
        app.click(&names::LINK_SUBMIT);
        app.click(&no);
        app.until(|app| !app.has(&names::TRUST));
        assert!(app.has(&names::LINK));
        assert!(!app.has(&names::LINK_REFUSAL));
    }
    app.click(&names::LINK_SUBMIT);
    app.click(&names::TRUST_CONNECT);
    app.until(|app| app.has(&names::LINK_REFUSAL));
    assert_eq!(app.count(), 0);

    // The same link isn't asked about again.
    app.window.simulate_input(SECRET);
    app.click(&names::LINK_SUBMIT);
    app.until(|app| {
        assert!(!app.has(&names::TRUST));
        app.count() == 1
    });
    app.until(|app| !app.has(&names::LINK));
    let hosts = app.kept.hosts.clone();
    app.window.read(|cx| {
        let host = &hosts.read(cx).all()[0];
        assert_eq!(
            (host.server_id().as_str(), host.label()),
            ("srv_test", "Box")
        );
        assert_eq!(host.password().map(|it| it.reveal()), Some(SECRET));
        let [Connection::Relay(relayed)] = host.connections() else {
            panic!("{:?}", host.connections());
        };
        assert!(relayed.is_protected);
        assert_eq!(relayed.endpoint.to_string(), format!("127.0.0.1:{port}"));
    });
}

#[test]
fn a_relay_that_is_not_there_is_told_in_the_form() {
    let network = tokio::runtime::Runtime::new().unwrap();
    let _guard = network.enter();
    let mut app = App::open();
    // Nobody listens there.
    app.paste(link(1));
    app.click(&names::LINK_SUBMIT);
    app.click(&names::TRUST_CONNECT);
    app.until(|app| app.has(&names::LINK_FAILURE));
    assert_eq!(app.count(), 0);
}
