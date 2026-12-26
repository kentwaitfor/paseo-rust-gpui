//! A daemon behind a relay, over real sockets on this machine. The relay only passes messages on,
//! so here the daemon's side of the encryption answers at once.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use paseo_client::Settings;
use paseo_client::address::Address;
use paseo_client::connection::State;
use paseo_client::hello::{ClientId, Introduction, Password};
use paseo_network::Client;
use paseo_protocol::WSClientType;
use paseo_relay::{Channel, DaemonKeys, Frame, Received};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::{WebSocketStream, accept_hdr_async};

const PATIENCE: Duration = Duration::from_secs(20);
const SECRET: &str = "made-up";

type Socket = WebSocketStream<TcpStream>;

fn keys() -> DaemonKeys {
    DaemonKeys::read("AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=").unwrap()
}

fn random(bytes: &mut [u8]) {
    getrandom::fill(bytes).unwrap();
}

async fn relay() -> (TcpListener, Client) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let relay = listener.local_addr().unwrap().to_string();
    let address = Address::at_relay(&relay, false, "srv_test", *keys().public()).unwrap();
    let mut introduction = Introduction::new(ClientId::new("test").unwrap(), WSClientType::Cli);
    introduction.password = Password::new(SECRET.into());
    let client = Client::start_with(Settings::new(address, introduction, || "q".into()));
    (listener, client)
}

/// Nothing that the relay gets to read has the password in it.
async fn accept(listener: &TcpListener) -> Socket {
    let look = |request: &Request, response: Response| {
        let place = "/ws?serverId=srv_test&role=client&v=2";
        assert_eq!(request.uri().to_string(), place);
        let headers = format!("{:?}", request.headers());
        assert!(!headers.contains(SECRET), "{headers}");
        assert!(!headers.contains("sec-websocket-protocol"), "{headers}");
        Ok(response)
    };
    let (stream, _) = listener.accept().await.unwrap();
    accept_hdr_async(stream, look).await.unwrap()
}

async fn text(socket: &mut Socket) -> String {
    let message = socket.next().await.unwrap().unwrap();
    message.into_text().unwrap().to_string()
}

async fn answer(socket: &mut Socket, hello: String) -> Channel {
    let (channel, ready) = paseo_relay::accept(&keys(), &Frame::Text(hello), random).unwrap();
    socket.send(Message::text(ready)).await.unwrap();
    channel
}

async fn hears(socket: &mut Socket, channel: &mut Channel) -> Value {
    let Message::Binary(sealed) = socket.next().await.unwrap().unwrap() else {
        panic!("it is not encrypted");
    };
    let received = channel.open(&Frame::Binary(sealed.into())).unwrap();
    let Received::Message(Frame::Text(text)) = received else {
        panic!("{received:?}");
    };
    serde_json::from_str(&text).unwrap()
}

/// Lets the client in once its hello has arrived.
async fn welcome(socket: &mut Socket, channel: &mut Channel) {
    let hello = hears(socket, channel).await;
    assert_eq!(hello["type"], "hello");
    assert_eq!(hello["auth"]["password"], SECRET);
    let payload = json!({ "status": "server_info", "serverId": "srv_test", "features": {} });
    let message = json!({ "type": "status", "payload": payload });
    let info = json!({ "type": "session", "message": message }).to_string();
    let Ok(Frame::Binary(sealed)) = channel.seal(&Frame::Text(info)) else {
        panic!("the client takes bytes");
    };
    socket.send(Message::binary(sealed)).await.unwrap();
}

async fn end(client: &Client) -> String {
    let ended = client.until(|status| matches!(status.state, State::Disconnected { .. }));
    let ended = tokio::time::timeout(PATIENCE, ended).await.unwrap();
    ended.unwrap().last_error.unwrap()
}

async fn close_code(socket: &mut Socket) -> u16 {
    loop {
        if let Message::Close(frame) = socket.next().await.unwrap().unwrap() {
            return frame.unwrap().code.into();
        }
    }
}

#[tokio::test]
async fn the_daemon_is_greeted_until_it_answers() {
    let (listener, client) = relay().await;
    let daemon = async {
        let mut socket = accept(&listener).await;
        let first = text(&mut socket).await;
        // Something that is no answer changes nothing.
        socket.send(Message::text("{}")).await.unwrap();
        let second = text(&mut socket).await;
        assert_eq!(first, second);
        let mut channel = answer(&mut socket, second).await;
        welcome(&mut socket, &mut channel).await;
        (socket, channel)
    };
    let (connected, _open) = tokio::join!(client.connect(), daemon);
    connected.unwrap();
}

#[tokio::test]
async fn an_older_daemon_is_not_trusted() {
    let (listener, client) = relay().await;
    let daemon = async {
        let mut socket = accept(&listener).await;
        text(&mut socket).await;
        let ready = json!({ "type": "e2ee_ready" }).to_string();
        socket.send(Message::text(ready)).await.unwrap();
        close_code(&mut socket).await
    };
    let (failed, code) = tokio::join!(client.connect(), daemon);
    let reason = "Endpoint security handshake failed: daemon offered only legacy endpoint security";
    assert_eq!(failed.unwrap_err().to_string(), reason);
    assert_eq!(code, 4002);
    // Trying again could not help.
    let again = tokio::time::timeout(Duration::from_secs(3), listener.accept()).await;
    assert!(again.is_err());
}

#[tokio::test]
async fn nothing_is_read_that_is_not_encrypted() {
    let (listener, client) = relay().await;
    let daemon = async {
        let mut socket = accept(&listener).await;
        let hello = text(&mut socket).await;
        let mut channel = answer(&mut socket, hello).await;
        welcome(&mut socket, &mut channel).await;
        socket
    };
    let (connected, mut socket) = tokio::join!(client.connect(), daemon);
    connected.unwrap();
    client.set_reconnects(false);
    socket.send(Message::text("{}")).await.unwrap();
    let (reason, code) = tokio::join!(end(&client), close_code(&mut socket));
    assert_eq!(reason, "Received plaintext frame on encrypted channel");
    assert_eq!(code, 4003);
}

#[tokio::test]
async fn it_greets_the_daemon_anew_after_the_relay_was_gone() {
    let (listener, client) = relay().await;
    let daemon = async {
        for goes in [true, false] {
            let mut socket = accept(&listener).await;
            let hello = text(&mut socket).await;
            let mut channel = answer(&mut socket, hello).await;
            welcome(&mut socket, &mut channel).await;
            if !goes {
                return socket;
            }
        }
        unreachable!("the second connection stays");
    };
    let (connected, _socket) = tokio::join!(client.connect(), daemon);
    connected.unwrap();
    let connected = client.until(|status| status.state == State::Connected);
    tokio::time::timeout(PATIENCE, connected).await.unwrap();
}

#[tokio::test]
async fn it_goes_through_the_relay_once_the_daemon_answers_there() {
    let (listener, client) = relay().await;
    let daemon = async {
        let mut socket = accept(&listener).await;
        let hello = text(&mut socket).await;
        let mut channel = answer(&mut socket, hello).await;
        welcome(&mut socket, &mut channel).await;
        socket
    };
    let (connected, mut first) = tokio::join!(client.connect(), daemon);
    connected.unwrap();
    // The same relay will do as another way.
    let relay = listener.local_addr().unwrap().to_string();
    let address = Address::at_relay(&relay, false, "srv_test", *keys().public()).unwrap();
    let daemon = async {
        let mut socket = accept(&listener).await;
        text(&mut socket).await;
        assert_eq!(client.status().state, State::Connected);
        let hello = text(&mut socket).await;
        let mut channel = answer(&mut socket, hello).await;
        welcome(&mut socket, &mut channel).await;
        assert_eq!(close_code(&mut first).await, 1000);
        socket
    };
    let (moved, _second) = tokio::join!(client.move_to(address), daemon);
    moved.unwrap();
    let connected = client.until(|status| status.state == State::Connected);
    tokio::time::timeout(PATIENCE, connected).await.unwrap();
}
