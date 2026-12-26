//! Mac, Linux and iOS.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use paseo_client::address::{Address, Ssh};
use paseo_client::frames::{Frame, LARGEST};
use paseo_client::hello::Password;
use rustls::ClientConfig;
use rustls::pki_types::{InvalidDnsNameError, ServerName};
use rustls_platform_verifier::ConfigVerifierExt;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpStream, UnixStream};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::http::header::{AUTHORIZATION, SEC_WEBSOCKET_PROTOCOL};
use tokio_tungstenite::tungstenite::http::{HeaderValue, Uri};
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{WebSocketStream, client_async_with_config};

use crate::network::{Network, Report, Reports, Socket, code_to_send, subprotocol};
use crate::ssh;

/// How long a daemon has to answer a goodbye.
const GOODBYE: Duration = Duration::from_secs(5);
/// What WebSockets say when the other side went away without a goodbye, or gave no code.
const WITHOUT_GOODBYE: u16 = 1006;
const WITHOUT_CODE: u16 = 1005;

/// What Paseo says when a connection ends before the daemon answers.
const HUNG_UP: &str = "socket hang up";

/// Needs a Tokio runtime around it.
pub(crate) struct Native;

pub(crate) struct NativeSocket {
    orders: UnboundedSender<Order>,
    /// The bytes of all orders that are not sent yet.
    waiting: Arc<AtomicUsize>,
}

enum Order {
    Send(Frame),
    Close(CloseFrame),
}

impl Network for Native {
    type Socket = NativeSocket;

    fn open(
        &self,
        address: &Address,
        password: Option<&Password>,
        reports: Reports,
    ) -> NativeSocket {
        let (sender, orders) = unbounded_channel();
        let request = request(address, password);
        let address = address.clone();
        let waiting = Arc::new(AtomicUsize::new(0));
        let sent = waiting.clone();
        tokio::spawn(async move {
            if let Err(failure) = run(request, address, orders, &sent, &reports).await {
                reports.send(Report::Failed(Some(failure.to_string())));
            }
        });
        NativeSocket {
            orders: sender,
            waiting,
        }
    }

    fn sleep(&self, time: Duration) -> impl Future<Output = ()> {
        tokio::time::sleep(time)
    }
}

impl Socket for NativeSocket {
    fn send(&mut self, frame: Frame) {
        self.waiting.fetch_add(size(&frame), Ordering::Relaxed);
        let _ = self.orders.send(Order::Send(frame));
    }

    fn waiting(&self) -> usize {
        self.waiting.load(Ordering::Relaxed)
    }

    fn close(self, code: u16, reason: &str) {
        let _ = self.orders.send(Order::Close(CloseFrame {
            code: code_to_send(code).into(),
            reason: reason.into(),
        }));
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Failure {
    #[error(transparent)]
    Network(#[from] std::io::Error),
    #[error(transparent)]
    Security(#[from] rustls::Error),
    #[error(transparent)]
    Name(#[from] InvalidDnsNameError),
    #[error("Unexpected server response: {0}")]
    Refused(u16),
    #[error("{0}")]
    WebSocket(Box<Error>),
    #[error("Failed to connect to local daemon socket: {0}")]
    Local(Box<Failure>),
    #[error("Failed to connect to Remote SSH host {machine}: {why}")]
    Remote { machine: String, why: String },
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        match error {
            Error::Http(response) => Self::Refused(response.status().as_u16()),
            Error::Io(error) => Self::Network(error),
            other => Self::WebSocket(Box::new(other)),
        }
    }
}

fn request(address: &Address, password: Option<&Password>) -> Result<Request, Error> {
    let mut request = address.as_str().into_client_request()?;
    if let (Some(protocol), Some(bearer)) = (
        subprotocol(password),
        password.and_then(Password::as_bearer),
    ) {
        let headers = request.headers_mut();
        for (name, value) in [
            (SEC_WEBSOCKET_PROTOCOL, protocol),
            (AUTHORIZATION, format!("Bearer {bearer}")),
        ] {
            let mut value =
                HeaderValue::try_from(value).map_err(|error| Error::HttpFormat(error.into()))?;
            value.set_sensitive(true);
            headers.insert(name, value);
        }
    }
    Ok(request)
}

pub(crate) trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<S: AsyncRead + AsyncWrite + Send + Unpin> Stream for S {}

type WebSocket = WebSocketStream<Box<dyn Stream>>;

/// Lives as long as the WebSocket.
async fn run(
    request: Result<Request, Error>,
    address: Address,
    mut orders: UnboundedReceiver<Order>,
    waiting: &AtomicUsize,
    reports: &Reports,
) -> Result<(), Failure> {
    let socket = tokio::select! {
        socket = connect(request?, &address) => socket?,
        // Before it is open, there is nothing to order but its end.
        _ = orders.recv() => return Ok(()),
    };
    reports.send(Report::Opened);
    let (sink, stream) = socket.split();
    let mut writing = std::pin::pin!(write(sink, orders, waiting));
    let mut reading = std::pin::pin!(read(stream, reports));
    tokio::select! {
        result = &mut reading => result,
        // Reading on lets the daemon say goodbye as well.
        () = &mut writing => timeout(GOODBYE, reading).await.unwrap_or(Ok(())),
    }
}

async fn connect(request: Request, address: &Address) -> Result<WebSocket, Failure> {
    if let Some(way) = address.ssh() {
        return through_ssh(request, way).await;
    }
    if let Some(local) = address.socket() {
        let greeted = async {
            let stream = UnixStream::connect(local).await?;
            greet(request, Box::new(stream)).await
        };
        return greeted.await.map_err(|why| Failure::Local(Box::new(why)));
    }
    let stream = connect_to(request.uri()).await?;
    greet(request, stream).await
}

async fn through_ssh(request: Request, way: &Ssh) -> Result<WebSocket, Failure> {
    let failed = |why: String| Failure::Remote {
        machine: way.machine().to_owned(),
        why,
    };
    let (tunnel, end) =
        ssh::start("ssh", way).map_err(|why| failed(format!("{HUNG_UP}: {why}")))?;
    match greet(request, Box::new(tunnel)).await {
        Ok(socket) => Ok(socket),
        Err(why) => {
            let why = match why {
                // The program ended, and what it wrote says why.
                Failure::Network(_) | Failure::WebSocket(_) => HUNG_UP.into(),
                other => other.to_string(),
            };
            let detail = end.detail().await.map(|detail| format!(": {detail}"));
            Err(failed(why + &detail.unwrap_or_default()))
        }
    }
}

async fn greet(request: Request, stream: Box<dyn Stream>) -> Result<WebSocket, Failure> {
    let limits = WebSocketConfig::default()
        .max_message_size(Some(LARGEST))
        .max_frame_size(Some(LARGEST));
    let (socket, _) = client_async_with_config(request, stream, Some(limits)).await?;
    Ok(socket)
}

/// Connects to where the address says.
pub(crate) async fn connect_to(address: &Uri) -> Result<Box<dyn Stream>, Failure> {
    let host = address.host().unwrap_or_default();
    let host = host.trim_matches(['[', ']']).to_owned();
    let is_secure = matches!(address.scheme_str(), Some("wss" | "https"));
    let port = address.port_u16();
    let port = port.unwrap_or(if is_secure { 443 } else { 80 });
    reach(host, port, is_secure).await
}

/// Connects to another computer. `host` has no brackets around it.
pub(crate) async fn reach(
    host: String,
    port: u16,
    is_secure: bool,
) -> Result<Box<dyn Stream>, Failure> {
    let stream = TcpStream::connect((host.as_str(), port)).await?;
    stream.set_nodelay(true)?;
    Ok(if is_secure {
        let config = Arc::new(ClientConfig::with_platform_verifier()?);
        let name = ServerName::try_from(host)?;
        Box::new(TlsConnector::from(config).connect(name, stream).await?)
    } else {
        Box::new(stream)
    })
}

/// Ends once it said goodbye, or cannot send any more. Then reading tells what happened.
async fn write(
    mut sink: SplitSink<WebSocket, Message>,
    mut orders: UnboundedReceiver<Order>,
    waiting: &AtomicUsize,
) {
    while let Some(order) = orders.recv().await {
        let size = match &order {
            Order::Send(frame) => size(frame),
            Order::Close(_) => 0,
        };
        let (message, is_last) = match order {
            Order::Send(Frame::Text(text)) => (Message::text(text), false),
            Order::Send(Frame::Binary(bytes)) => (Message::binary(bytes), false),
            Order::Close(frame) => (Message::Close(Some(frame)), true),
        };
        if sink.send(message).await.is_err() || is_last {
            return;
        }
        waiting.fetch_sub(size, Ordering::Relaxed);
    }
}

fn size(frame: &Frame) -> usize {
    match frame {
        Frame::Text(text) => text.len(),
        Frame::Binary(bytes) => bytes.len(),
    }
}

async fn read(mut stream: SplitStream<WebSocket>, reports: &Reports) -> Result<(), Failure> {
    let mut end = None;
    loop {
        let next = match &end {
            None => stream.next().await,
            // Only the daemon's end of the connection is left to wait for.
            Some(_) => timeout(GOODBYE, stream.next()).await.unwrap_or(None),
        };
        match next {
            Some(Ok(Message::Text(text))) => {
                reports.send(Report::Received(Frame::Text(text.as_str().to_owned())));
            }
            Some(Ok(Message::Binary(bytes))) => {
                reports.send(Report::Received(Frame::Binary(bytes.into())));
            }
            Some(Ok(Message::Close(frame))) => {
                end = Some(match frame {
                    Some(frame) => (frame.code.into(), frame.reason.as_str().to_owned()),
                    None => (WITHOUT_CODE, String::new()),
                });
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => {}
            Some(Err(error @ (Error::Capacity(_) | Error::Utf8(_)))) => return Err(error.into()),
            // The network went away, or the daemon did not say goodbye properly.
            Some(Err(_)) | None => {
                let (code, reason) = end.unwrap_or((WITHOUT_GOODBYE, String::new()));
                reports.send(Report::Closed {
                    code: Some(code),
                    reason,
                });
                return Ok(());
            }
        }
    }
}
