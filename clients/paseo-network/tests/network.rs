//! What a client makes of a network that misbehaves, over real sockets on this machine.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use paseo_client::connection::State;
use paseo_client::hello::{ClientId, Introduction};
use paseo_client::{Failure, Settings};
use paseo_network::{Client, News};
use paseo_protocol::WSClientType;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::{WebSocketStream, accept_async};

const PATIENCE: Duration = Duration::from_secs(20);

fn client(port: u16) -> Client {
    let introduction = Introduction::new(ClientId::new("test").unwrap(), WSClientType::Cli);
    let address = format!("ws://127.0.0.1:{port}/ws").parse().unwrap();
    let mut settings = Settings::new(address, introduction, || "q".into());
    settings.retry.first = Duration::from_millis(1);
    let client = Client::start_with(settings);
    client.set_reconnects(false);
    client
}

async fn listener() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

async fn accept(listener: &TcpListener) -> WebSocketStream<TcpStream> {
    let (stream, _) = listener.accept().await.unwrap();
    accept_async(stream).await.unwrap()
}

/// Takes the client in after its hello.
async fn welcome(listener: &TcpListener) -> WebSocketStream<TcpStream> {
    let mut socket = accept(listener).await;
    let hello = socket.next().await.unwrap().unwrap();
    assert!(hello.to_text().unwrap().contains("hello"));
    let info = json!({
        "type": "session",
        "message": {
            "type": "status", "payload": { "status": "server_info", "serverId": "srv_test" },
        },
    });
    let info = Message::text(info.to_string());
    socket.send(info).await.unwrap();
    socket
}

async fn end(client: &Client) -> String {
    let ended = client.until(|status| matches!(status.state, State::Disconnected { .. }));
    let ended = tokio::time::timeout(PATIENCE, ended).await.unwrap();
    ended.unwrap().last_error.unwrap()
}

#[tokio::test]
async fn nobody_listens() {
    // The system gives this port to nobody, so no other test can listen there meanwhile.
    let port = 1;
    let failure = client(port).connect().await.unwrap_err();
    assert!(failure.to_string().contains("refused"), "{failure}");
}

#[tokio::test]
async fn it_is_not_a_daemon() {
    let (listener, port) = listener().await;
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let answer = b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n";
        stream.write_all(answer).await.unwrap();
        // Keeps the connection, so that only the answer counts.
        tokio::time::sleep(PATIENCE).await;
    });
    let failure = client(port).connect().await.unwrap_err();
    assert_eq!(failure.to_string(), "Unexpected server response: 502");
}

#[tokio::test]
async fn the_daemon_says_goodbye() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, mut socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    let goodbye = CloseFrame {
        code: 1012.into(),
        reason: "Restarting".into(),
    };
    socket.close(Some(goodbye)).await.unwrap();
    while socket.next().await.is_some() {}
    drop(socket);
    assert_eq!(end(&client).await, "Restarting");
}

#[tokio::test]
async fn the_daemon_goes_without_a_word() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    drop(socket);
    assert_eq!(end(&client).await, "Transport closed (code 1006)");
}

#[tokio::test]
async fn it_connects_again_by_itself() {
    let (listener, port) = listener().await;
    let client = client(port);
    client.set_reconnects(true);
    let mut news = client.follow();
    let (connected, socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    drop(socket);
    let _socket = tokio::time::timeout(PATIENCE, welcome(&listener)).await;
    let mut states = vec![];
    while states
        .iter()
        .filter(|state| **state == State::Connected)
        .count()
        < 2
    {
        if let News::State(state) = news.recv().await.unwrap() {
            states.push(state);
        }
    }
    assert!(matches!(
        states[..],
        [
            State::Connecting { failures: 0 },
            State::Connected,
            State::Disconnected { .. },
            State::Connecting { failures: 1 },
            State::Connected
        ]
    ));
}

#[tokio::test]
async fn the_daemon_hears_when_the_last_copy_is_gone() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, mut socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    let copy = client.clone();
    drop(client);
    assert_eq!(copy.status().state, State::Connected);
    drop(copy);
    let last = tokio::time::timeout(PATIENCE, socket.next()).await;
    let Some(Ok(Message::Close(Some(frame)))) = last.unwrap() else {
        panic!("no goodbye");
    };
    assert_eq!(frame.reason.as_str(), "Client closed");
    assert_eq!(u16::from(frame.code), 1000);
}

#[tokio::test]
async fn a_closed_client_answers_at_once() {
    let client = client(1);
    client.close();
    assert_eq!(client.connect().await, Err(Failure::Closed));
    let measured = client.measure(PATIENCE).await;
    assert_eq!(measured, Err(Failure::Closed));
}
