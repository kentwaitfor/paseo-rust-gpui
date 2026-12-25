//! A client's connection over the relay, in the same form as one that came directly. What goes over
//! it is encrypted here.

use std::pin::Pin;
use std::task::{Context, Poll, ready};

use axum::extract::ws::Message;
use futures_util::{FutureExt, Sink, SinkExt, Stream, StreamExt};
use paseo_relay::{Channel, Close, Frame, Received};
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

use super::line::Farewell;

pub struct SealedSocket<S> {
    socket: S,
    channel: Channel,
    farewell: oneshot::Receiver<Farewell>,
    /// Nothing more comes in.
    is_over: bool,
}

impl<S> SealedSocket<S> {
    pub fn new(socket: S, channel: Channel, farewell: oneshot::Receiver<Farewell>) -> Self {
        Self {
            socket,
            channel,
            farewell,
            is_over: false,
        }
    }
}

/// `None` for what WebSockets say among themselves.
pub fn frame(message: tungstenite::Message) -> Option<Frame> {
    match message {
        tungstenite::Message::Text(text) => Some(Frame::Text(text.as_str().into())),
        tungstenite::Message::Binary(bytes) => Some(Frame::Binary(bytes.into())),
        _ => None,
    }
}

/// `None` closes without a reason.
pub fn close(close: Option<Close>) -> tungstenite::Message {
    tungstenite::Message::Close(close.map(|Close { code, reason }| CloseFrame {
        code: code.into(),
        reason: reason.into(),
    }))
}

fn sealed(frame: Frame) -> tungstenite::Message {
    match frame {
        Frame::Text(text) => tungstenite::Message::text(text),
        Frame::Binary(bytes) => tungstenite::Message::binary(bytes),
    }
}

impl<S> SealedSocket<S>
where
    S: Sink<tungstenite::Message> + Unpin,
{
    /// Sends without waiting. The rest goes out with the next message if the network is busy.
    fn put(&mut self, message: tungstenite::Message, context: &mut Context) {
        // An error shows at the next message as well.
        let _ = self.socket.start_send_unpin(message);
        let _ = self.socket.poll_flush_unpin(context);
    }
}

impl<S, E> Stream for SealedSocket<S>
where
    S: Stream<Item = Result<tungstenite::Message, E>> + Sink<tungstenite::Message> + Unpin,
    E: std::error::Error + Send + Sync + 'static,
{
    type Item = Result<Message, axum::Error>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<Option<Self::Item>> {
        let this = &mut *self;
        if this.is_over {
            return Poll::Ready(None);
        }
        if let Poll::Ready(farewell) = this.farewell.poll_unpin(context) {
            this.is_over = true;
            this.put(close(farewell.ok()), context);
            return Poll::Ready(None);
        }
        loop {
            let message = match ready!(this.socket.poll_next_unpin(context)) {
                Some(Ok(message)) => message,
                Some(Err(error)) => return Poll::Ready(Some(Err(axum::Error::new(error)))),
                None => return Poll::Ready(None),
            };
            let Some(frame) = frame(message) else {
                continue;
            };
            match this.channel.open(&frame) {
                Ok(Received::Message(Frame::Text(text))) => {
                    return Poll::Ready(Some(Ok(Message::Text(text.into()))));
                }
                Ok(Received::Message(Frame::Binary(bytes))) => {
                    return Poll::Ready(Some(Ok(Message::Binary(bytes.into()))));
                }
                Ok(Received::Again(answer)) => {
                    this.put(tungstenite::Message::text(answer), context);
                }
                Ok(Received::Nothing) => {}
                Err(wrong) => {
                    tracing::warn!(reason = wrong.reason, "the encryption of a client failed");
                    this.is_over = true;
                    this.put(close(Some(wrong)), context);
                    return Poll::Ready(None);
                }
            }
        }
    }
}

impl<S> Sink<Message> for SealedSocket<S>
where
    S: Sink<tungstenite::Message> + Unpin,
    S::Error: std::error::Error + Send + Sync + 'static,
{
    type Error = axum::Error;

    fn poll_ready(
        mut self: Pin<&mut Self>,
        context: &mut Context,
    ) -> Poll<Result<(), axum::Error>> {
        self.socket
            .poll_ready_unpin(context)
            .map_err(axum::Error::new)
    }

    fn start_send(mut self: Pin<&mut Self>, message: Message) -> Result<(), axum::Error> {
        let frame = match message {
            Message::Text(text) => Frame::Text(text.as_str().into()),
            Message::Binary(bytes) => Frame::Binary(bytes.into()),
            Message::Close(frame) => {
                let frame = frame.map(|frame| CloseFrame {
                    code: frame.code.into(),
                    reason: frame.reason.as_str().into(),
                });
                let close = tungstenite::Message::Close(frame);
                return self
                    .socket
                    .start_send_unpin(close)
                    .map_err(axum::Error::new);
            }
            // The daemon sends none of these itself, and the relay could read them.
            Message::Ping(_) | Message::Pong(_) => return Ok(()),
        };
        let message = self.channel.seal(&frame).map(sealed);
        let message = message.unwrap_or_else(|wrong| close(Some(wrong)));
        self.socket
            .start_send_unpin(message)
            .map_err(axum::Error::new)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        context: &mut Context,
    ) -> Poll<Result<(), axum::Error>> {
        self.socket
            .poll_flush_unpin(context)
            .map_err(axum::Error::new)
    }

    fn poll_close(
        mut self: Pin<&mut Self>,
        context: &mut Context,
    ) -> Poll<Result<(), axum::Error>> {
        self.socket
            .poll_close_unpin(context)
            .map_err(axum::Error::new)
    }
}

#[cfg(test)]
mod tests {
    use paseo_relay::{Answer, ClientHandshake, DaemonKeys, accept};
    use tokio::io::DuplexStream;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::protocol::Role;

    use super::*;

    type Plain = WebSocketStream<DuplexStream>;

    struct Pair {
        daemon: SealedSocket<Plain>,
        client: Plain,
        keys: Channel,
        hello: String,
        farewell: oneshot::Sender<Farewell>,
    }

    async fn pair() -> Pair {
        let (one, other) = tokio::io::duplex(1024 * 1024);
        let daemon = WebSocketStream::from_raw_socket(one, Role::Client, None).await;
        let client = WebSocketStream::from_raw_socket(other, Role::Server, None).await;
        let keys = DaemonKeys::read(&format!("{}=", "A".repeat(43))).unwrap();
        let handshake = ClientHandshake::new(keys.public(), rand::fill).unwrap();
        let hello = handshake.hello().to_owned();
        let accepted = accept(&keys, &Frame::Text(hello.clone()), rand::fill);
        let (channel, ready) = accepted.unwrap();
        let Ok(Answer::Open(keys)) = handshake.read(&Frame::Text(ready)) else {
            panic!("no channel");
        };
        let (farewell, comes) = oneshot::channel();
        Pair {
            daemon: SealedSocket::new(daemon, channel, comes),
            client,
            keys,
            hello,
            farewell,
        }
    }

    async fn heard(client: &mut Plain) -> tungstenite::Message {
        client.next().await.unwrap().unwrap()
    }

    #[tokio::test]
    async fn messages_are_readable_only_at_the_two_ends() {
        let mut pair = pair().await;
        for frame in [Frame::Text("hé".into()), Frame::Binary(vec![1, 2])] {
            let sent = pair.keys.seal(&frame).unwrap();
            pair.client.send(sealed(sent)).await.unwrap();
        }
        let next = pair.daemon.next().await.unwrap().unwrap();
        assert_eq!(next, Message::Text("hé".into()));
        let next = pair.daemon.next().await.unwrap().unwrap();
        assert_eq!(next, Message::Binary(vec![1, 2].into()));

        pair.daemon
            .send(Message::Text("secret".into()))
            .await
            .unwrap();
        let sent = heard(&mut pair.client).await;
        assert!(!String::from_utf8_lossy(&sent.clone().into_data()).contains("secret"));
        let opened = pair.keys.open(&frame(sent).unwrap()).unwrap();
        assert_eq!(opened, Received::Message(Frame::Text("secret".into())));
    }

    #[tokio::test]
    async fn a_client_that_missed_the_answer_gets_it_again() {
        let mut pair = pair().await;
        let hello = tungstenite::Message::text(pair.hello.clone());
        pair.client.send(hello).await.unwrap();
        let both = tokio::join!(
            tokio::time::timeout(std::time::Duration::from_millis(50), pair.daemon.next()),
            heard(&mut pair.client),
        );
        assert!(both.0.is_err(), "a greeting is no message of the client");
        assert!(both.1.into_text().unwrap().contains("ready"));
    }

    #[tokio::test]
    async fn a_message_that_is_not_encrypted_ends_the_connection() {
        let mut pair = pair().await;
        let open = tungstenite::Message::text(r#"{"type":"ping"}"#);
        pair.client.send(open).await.unwrap();
        assert!(pair.daemon.next().await.is_none());
        let tungstenite::Message::Close(Some(close)) = heard(&mut pair.client).await else {
            panic!("no close");
        };
        assert_eq!(u16::from(close.code), 1011);
        assert!(pair.daemon.next().await.is_none());
    }

    #[tokio::test]
    async fn a_farewell_reaches_the_other_side() {
        let mut one = pair().await;
        one.farewell
            .send(Close {
                code: 1001,
                reason: "Client disconnected",
            })
            .unwrap();
        assert!(one.daemon.next().await.is_none());
        let tungstenite::Message::Close(Some(close)) = heard(&mut one.client).await else {
            panic!("no close");
        };
        assert_eq!(close.reason.as_str(), "Client disconnected");

        let mut one = pair().await;
        drop(one.farewell);
        assert!(one.daemon.next().await.is_none());
        assert_eq!(
            heard(&mut one.client).await,
            tungstenite::Message::Close(None)
        );
    }
}
