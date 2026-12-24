//! WebSocket connections: the first message, then requests and their answers.

mod agent_requests;
mod creations;
mod describe;
mod describe_agent;
mod guard;
mod handshake;
mod outbox;
mod requests;
mod server_info;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::{any, get};
use futures_util::future::BoxFuture;
use paseo_protocol::{
    ClientFrame, DaemonFrame, DecodeError, SessionInboundMessage, WSPongMessage, decode, encode,
};

use self::outbox::{Outbox, Outgoing};
use crate::agents::Agents;
use crate::passwords::Passwords;
use crate::updates::Updates;
use crate::workspaces::Directory;
pub use creations::Creations;
pub use server_info::ServerIdentity;

const HELLO_LIMIT: Duration = Duration::from_secs(15);

/// Everything a connection can reach.
pub struct Daemon {
    pub identity: ServerIdentity,
    pub passwords: Passwords,
    pub workspaces: Directory,
    pub agents: Agents,
    pub creations: Creations,
    pub updates: Arc<Updates>,
}

pub fn routes(daemon: Arc<Daemon>) -> Router {
    Router::new()
        .route("/ws", any(open))
        .route("/api/health", get(server_info::health))
        .layer(axum::middleware::from_fn(guard::check))
        .with_state(daemon)
}

async fn open(State(daemon): State<Arc<Daemon>>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| async move {
        // An error here means the client is gone, which is an ordinary end.
        if let Err(error) = serve(&daemon, socket).await {
            tracing::debug!(%error, "connection lost");
        }
    })
}

/// Why the daemon ends a connection.
#[derive(Debug, PartialEq, Eq)]
struct Goodbye {
    code: u16,
    reason: &'static str,
}

impl Goodbye {
    const HELLO_TIMEOUT: Self = Self {
        code: 4001,
        reason: "Hello timeout",
    };
    const INVALID_HELLO: Self = Self {
        code: 4002,
        reason: "Invalid hello",
    };
    const TOO_EARLY: Self = Self {
        code: 4002,
        reason: "Session message before hello",
    };
    const SECOND_HELLO: Self = Self {
        code: 4002,
        reason: "Unexpected hello",
    };
    /// 1013 means "try again later".
    const TOO_SLOW: Self = Self {
        code: 1013,
        reason: "Too many messages waiting",
    };
}

async fn serve(daemon: &Arc<Daemon>, mut socket: WebSocket) -> Result<(), axum::Error> {
    let welcome = tokio::time::timeout(HELLO_LIMIT, first_message(&mut socket)).await;
    let hello = match welcome {
        Err(_) => return close(socket, Goodbye::HELLO_TIMEOUT).await,
        Ok(Err(goodbye)) => return close(socket, goodbye).await,
        Ok(Ok(None)) => return Ok(()),
        Ok(Ok(Some(hello))) => hello,
    };
    if let Err(refusal) = handshake::check(&hello, &daemon.passwords).await {
        if let Some(notice) = handshake::notice(&hello, refusal) {
            send(&mut socket, &DaemonFrame::HelloRejected(Box::new(notice))).await?;
        }
        return close(socket, handshake::goodbye(refusal)).await;
    }
    if hello.client_id.trim().is_empty() {
        return close(socket, Goodbye::INVALID_HELLO).await;
    }
    send(&mut socket, &server_info::message(daemon)).await?;

    let (outbox, mut inbox) = Outbox::new(&daemon.updates);
    loop {
        tokio::select! {
            message = socket.recv() => {
                let Some(message) = message else { return Ok(()) };
                let Some(text) = text_of(message?) else { continue };
                if let Err(goodbye) = read(daemon, text, &outbox).await {
                    return close(socket, goodbye).await;
                }
            }
            outgoing = inbox.queue.recv() => match outgoing {
                Some(Outgoing::Frame(frame)) => send(&mut socket, &frame).await?,
                Some(Outgoing::Update(update)) => {
                    for frame in outbox.messages(&update, daemon).await {
                        send(&mut socket, &frame).await?;
                    }
                }
                // This function holds a sender, so the queue stays open.
                None => return Ok(()),
            },
            () = inbox.behind.notified() => return close(socket, Goodbye::TOO_SLOW).await,
        }
    }
}

/// Takes one message from the client. Requests are answered at the same time as others, so a slow
/// one holds nothing up.
async fn read(daemon: &Arc<Daemon>, text: String, outbox: &Outbox) -> Result<(), Goodbye> {
    let request = match decode::<ClientFrame>(&text) {
        Ok(decoded) => match decoded.message {
            ClientFrame::Ping(_) => {
                let pong = WSPongMessage {
                    r#type: Default::default(),
                };
                outbox.frame(DaemonFrame::Pong(Box::new(pong))).await;
                return Ok(());
            }
            ClientFrame::Hello(_) | ClientFrame::TunnelHello(_) => {
                return Err(Goodbye::SECOND_HELLO);
            }
            ClientFrame::RecordingState(_) => return Ok(()),
            ClientFrame::Session(request) => request.message,
        },
        Err(error) => {
            outbox.frame(requests::refuse(&text, &error)).await;
            return Ok(());
        }
    };
    let stops_with_client = matches!(request, SessionInboundMessage::WaitForFinishRequest(_));
    if let Some(task) = requests::subscribe(request, outbox).await {
        let (daemon, outbox) = (Arc::clone(daemon), outbox.clone());
        let mut work: BoxFuture<'static, ()> = Box::pin(async move {
            let answer = requests::answer(&daemon, task, &text, &outbox);
            if stops_with_client {
                tokio::select! { () = answer => {}, () = outbox.gone() => {} }
            } else {
                answer.await;
            }
        });
        // Requests begin in the order in which they came, up to the first point where they wait.
        // A client may answer an agent's question and wait for the agent, without a pause.
        //
        // The work goes on without the client, so that a lost connection leaves nothing half done.
        if futures_util::poll!(&mut work).is_pending() {
            tokio::spawn(work);
        }
    }
    Ok(())
}

/// Waits for the client's first message. `None` means it left without one.
async fn first_message(
    socket: &mut WebSocket,
) -> Result<Option<Box<paseo_protocol::WSHelloMessage>>, Goodbye> {
    while let Some(Ok(message)) = socket.recv().await {
        if matches!(message, Message::Binary(_)) {
            return Err(Goodbye::TOO_EARLY);
        }
        let Some(text) = text_of(message) else {
            continue;
        };
        return match decode::<ClientFrame>(&text) {
            Ok(decoded) => match decoded.message {
                ClientFrame::Hello(hello) => Ok(Some(hello)),
                _ => Err(Goodbye::TOO_EARLY),
            },
            Err(
                DecodeError::Syntax(_) | DecodeError::Invalid { .. } | DecodeError::Mismatch(_),
            ) => Err(Goodbye::INVALID_HELLO),
        };
    }
    Ok(None)
}

fn text_of(message: Message) -> Option<String> {
    match message {
        Message::Text(text) => Some(text.as_str().to_owned()),
        // Binary messages carry terminals and files, which the daemon does not have yet.
        _ => None,
    }
}

async fn send(socket: &mut WebSocket, message: &DaemonFrame) -> Result<(), axum::Error> {
    let text = encode(message).map_err(axum::Error::new)?;
    socket.send(Message::Text(text.into())).await
}

async fn close(mut socket: WebSocket, goodbye: Goodbye) -> Result<(), axum::Error> {
    let Goodbye { code, reason } = goodbye;
    socket
        .send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        })))
        .await?;
    // The client answers with a close of its own. Without this the last message can be cut off.
    let _ = tokio::time::timeout(Duration::from_secs(1), async {
        while let Some(Ok(_)) = socket.recv().await {}
    })
    .await;
    Ok(())
}
