//! Goes other ways to a made-up daemon on this machine.

use std::thread;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use gpui::{TestAppContext, WeakEntity};
use paseo_client::connection::State;
use paseo_hosts::{Connection, Direct, Endpoint, Reached, ServerId};
use paseo_workspaces::HostId;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use tokio::task::JoinSet;
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

use super::Daemons;

/// One way to a daemon. It ends when this is dropped.
pub(super) struct Way {
    pub(super) port: u16,
    _serves: JoinSet<()>,
}

pub(super) fn way(network: &Runtime, id: &'static str) -> Way {
    way_at(network, id, 0)
}

/// 0 stands for any port.
pub(super) fn way_at(network: &Runtime, id: &'static str, port: u16) -> Way {
    serve_at(network, id, port, None)
}

/// It takes only this password.
pub(super) fn guarded_way(network: &Runtime, id: &'static str, password: &'static str) -> Way {
    serve_at(network, id, 0, Some(password))
}

fn serve_at(network: &Runtime, id: &'static str, port: u16, password: Option<&'static str>) -> Way {
    let listener = network.block_on(TcpListener::bind(("127.0.0.1", port)));
    let listener = listener.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut serves = JoinSet::new();
    serves.spawn_on(serve(listener, id, password), network.handle());
    Way {
        port,
        _serves: serves,
    }
}

/// A client with a password names a protocol, and wants to hear it again.
#[expect(clippy::unnecessary_wraps, reason = "the library wants it so")]
fn take_protocol(request: &Request, mut response: Response) -> Result<Response, ErrorResponse> {
    const PROTOCOL: &str = "sec-websocket-protocol";
    if let Some(wanted) = request.headers().get(PROTOCOL) {
        response.headers_mut().insert(PROTOCOL, wanted.clone());
    }
    Ok(response)
}

async fn serve(listener: TcpListener, id: &'static str, password: Option<&'static str>) {
    let mut sockets = JoinSet::new();
    while let Ok((stream, _)) = listener.accept().await {
        sockets.spawn(async move {
            let Ok(mut socket) = accept_hdr_async(stream, take_protocol).await else {
                return;
            };
            while let Some(Ok(message)) = socket.next().await {
                let Message::Text(text) = message else {
                    continue;
                };
                let message: Value = serde_json::from_str(&text).unwrap();
                let is_hello = message["type"] == "hello";
                let is_wrong =
                    is_hello && password.is_some_and(|own| message["auth"]["password"] != own);
                let answer = match message["type"].as_str() {
                    Some("hello") if is_wrong => json!({
                        "type": "hello.rejected",
                        "reason": "incorrect_password",
                        "accepts": ["password"],
                    }),
                    Some("hello") => json!({
                        "type": "session",
                        "message": {
                            "type": "status",
                            "payload": {
                                "status": "server_info",
                                "serverId": id,
                                "hostname": "Box",
                                "features": {},
                            },
                        },
                    }),
                    Some("ping") => json!({ "type": "pong" }),
                    _ => continue,
                };
                let sent = socket.send(Message::text(answer.to_string())).await;
                if sent.is_err() {
                    return;
                }
                if is_wrong {
                    let _ = socket.close(None).await;
                    return;
                }
            }
        });
    }
}

pub(super) fn at(port: u16) -> Connection {
    Connection::Tcp(Direct {
        endpoint: Endpoint::read(&format!("127.0.0.1:{port}")).unwrap(),
        use_tls: false,
    })
}

/// A window that knows the daemon `one` at these ports, and prefers the first.
fn open(app: &mut TestAppContext, ports: &[u16]) -> WeakEntity<Daemons> {
    let kept = crate::tests::start(app);
    kept.hosts.update(app, |hosts, cx| {
        let keep = |hosts: &mut paseo_hosts::Registry, now: &str| {
            for port in ports {
                let reached = Reached {
                    server_id: ServerId::new("one").unwrap(),
                    label: None,
                    connection: at(*port),
                    password: None,
                };
                hosts.keep(reached, now);
            }
        };
        hosts.change(keep, cx);
    });
    crate::tests::open(&kept, app).1
}

/// The connections are real, so it takes real time.
#[track_caller]
fn until_at(app: &TestAppContext, daemons: &WeakEntity<Daemons>, ports: &[u16]) -> u16 {
    for _ in 0..1000 {
        app.executor().advance_clock(Duration::from_millis(50));
        app.run_until_parked();
        let there = daemons.read_with(app, |daemons, _| {
            let mut links = daemons.links.values();
            let link = links.find(|link| link.client.status().state == State::Connected)?;
            let mut ports = ports.iter().copied();
            ports.find(|port| link.connection == at(*port))
        });
        if let Some(port) = there.unwrap() {
            return port;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("it did not go there");
}

#[test]
fn it_goes_another_way_when_one_is_not_there() {
    let network = Runtime::new().unwrap();
    let _guard = network.enter();
    let (first, second) = (way(&network, "one"), way(&network, "one"));
    let (first_port, second_port) = (first.port, second.port);
    drop(first);
    let mut app = TestAppContext::single();
    let daemons = open(&mut app, &[first_port, second_port]);
    until_at(&app, &daemons, &[second_port]);
}

#[test]
fn it_goes_another_way_when_the_one_in_use_ends() {
    let network = Runtime::new().unwrap();
    let _guard = network.enter();
    let (first, second) = (way(&network, "one"), way(&network, "one"));
    let mut app = TestAppContext::single();
    let daemons = open(&mut app, &[first.port, second.port]);
    // On a busy machine the second can be the faster one.
    let own = until_at(&app, &daemons, &[first.port, second.port]);
    let (ends, stays) = if own == first.port {
        (first, second)
    } else {
        (second, first)
    };
    drop(ends);
    until_at(&app, &daemons, &[stays.port]);
    // The screens keep the same link, and know where it leads now.
    let known = daemons.read_with(&app, |daemons, _| {
        let shown = daemons.shown.as_ref()?;
        let own = &shown.hosts.at(&HostId("one".into()))?.own;
        Some(own.connection.borrow().clone())
    });
    assert_eq!(known.unwrap(), Some(at(stays.port)));
}

#[test]
fn it_does_not_go_to_another_daemon() {
    let network = Runtime::new().unwrap();
    let _guard = network.enter();
    let (first, other, last) = (
        way(&network, "one"),
        way(&network, "two"),
        way(&network, "one"),
    );
    let ports = [first.port, other.port, last.port];
    drop(first);
    let mut app = TestAppContext::single();
    let daemons = open(&mut app, &ports);
    until_at(&app, &daemons, &[last.port]);
}
