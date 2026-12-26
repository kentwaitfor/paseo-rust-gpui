//! Asks a running daemon, as Paseo's own command does it.

use std::path::Path;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpStream, UnixStream};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use super::failure::Failure;
use super::{PAUSE, quoted};
use crate::adapters::files;
use crate::adapters::listening::Address;
use crate::adapters::lock_file::Instance;
use crate::config::log_of;
use crate::connections::PASEO_VERSION;
use crate::lifecycle::TerminalFate;

pub const LOST: &str = "DAEMON_CONNECTION_LOST";
pub const TOO_LATE: &str = "DAEMON_REQUEST_TIMEOUT";
pub const UNREACHABLE: &str = "DAEMON_UNREACHABLE";
pub const NOT_READY: &str = "DAEMON_NOT_READY";
pub const NOT_RUNNING: &str = "DAEMON_NOT_RUNNING";
pub const REPLACED: &str = "DAEMON_REPLACED";

trait Transport: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Transport for T {}

pub struct Client {
    socket: WebSocketStream<Box<dyn Transport>>,
    /// What the daemon says about itself.
    info: Value,
    is_open: bool,
}

impl Client {
    /// Only connects to `daemon`, not to one that took its place.
    pub async fn connect(home: &Path, daemon: &Instance, limit: Duration) -> Result<Self, Failure> {
        let connected = Self::try_connect(home, daemon, limit).await;
        connected.map_err(|failure| {
            let hint = match &*failure.code {
                "AUTH_REQUIRED" => {
                    "The daemon requires a password. Set PASEO_PASSWORD and retry.".into()
                }
                "AUTH_FAILED" => {
                    "The daemon rejected the password. Check PASEO_PASSWORD and retry.".into()
                }
                _ => format!("Start with: paseo-daemon start --home {}", quoted(home)),
            };
            let (home, why) = (home.display(), failure.message);
            let message = format!("Cannot connect to daemon at home {home}: {why}");
            Failure::new(failure.code, message).with_details(hint)
        })
    }

    async fn try_connect(home: &Path, daemon: &Instance, limit: Duration) -> Result<Self, Failure> {
        let (listen, owner) = wait_until_ready(home, daemon, limit).await?;
        let password = match owner {
            Some(_) => None,
            None => std::env::var("PASEO_PASSWORD").ok(),
        };
        let password = password.filter(|password| !password.trim().is_empty());
        let address = owner.unwrap_or(listen).parse()?;
        let hello = hello(client_id(home)?, password);
        let opened = timeout(limit, open(address, hello)).await;
        opened.unwrap_or_else(|_| Err(Failure::new(UNREACHABLE, "Connection timed out")))
    }

    pub fn says(&self, pointer: &str) -> &Value {
        self.info.pointer(pointer).unwrap_or(&Value::Null)
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub async fn status(&mut self, limit: Duration) -> Result<Value, Failure> {
        let kind = "daemon.get_status.request";
        self.ask(kind, Map::new(), limit).await
    }

    pub async fn shut_down(
        &mut self,
        terminals: TerminalFate,
        limit: Duration,
    ) -> Result<(), Failure> {
        let mut fields = Map::new();
        if terminals.stay() {
            fields.insert("keepTerminals".into(), true.into());
        }
        let asked = self.ask("shutdown_server_request", fields, limit).await;
        asked.map(drop)
    }

    pub async fn restart(
        &mut self,
        terminals: TerminalFate,
        limit: Duration,
    ) -> Result<(), Failure> {
        let mut fields = Map::from_iter([("reason".into(), "cli_restart".into())]);
        if !terminals.stay() {
            fields.insert("killTerminals".into(), true.into());
        }
        let asked = self.ask("restart_server_request", fields, limit).await;
        asked.map(drop)
    }

    /// The first answer to it.
    async fn ask(
        &mut self,
        kind: &str,
        mut message: Map<String, Value>,
        limit: Duration,
    ) -> Result<Value, Failure> {
        let id = uuid::Uuid::new_v4().to_string();
        message.insert("type".into(), kind.into());
        message.insert("requestId".into(), json!(id));
        let frame = json!({ "type": "session", "message": message });
        let answer = async {
            self.send(&frame).await?;
            loop {
                let mut frame = next(&mut self.socket).await?;
                let payload = frame["message"]["payload"].take();
                if payload["requestId"] != id {
                    continue;
                }
                if frame["message"]["type"] != "rpc_error" {
                    return Ok(payload);
                }
                let code = payload["code"].as_str().unwrap_or("UNKNOWN_ERROR");
                let error = payload["error"].as_str().unwrap_or_default();
                return Err(Failure::new(code, error));
            }
        };
        let answered = timeout(limit, answer).await.unwrap_or_else(|_| {
            let message = format!("No response to {kind} after {}ms", limit.as_millis());
            Err(Failure::new(TOO_LATE, message))
        });
        if matches!(&answered, Err(failure) if failure.code == LOST) {
            self.is_open = false;
        }
        answered
    }

    async fn send(&mut self, frame: &Value) -> Result<(), Failure> {
        let sent = self.socket.send(Message::text(frame.to_string())).await;
        sent.map_err(|error| Failure::new(LOST, error.to_string()))
    }

    pub async fn close(mut self) {
        // It can be gone already.
        let _ = timeout(PAUSE, self.socket.close(None)).await;
    }
}

/// Where it listens for everybody, and where only for the user.
async fn wait_until_ready(
    home: &Path,
    daemon: &Instance,
    limit: Duration,
) -> Result<(String, Option<String>), Failure> {
    let deadline = Instant::now() + limit;
    loop {
        let Some(now) = Instance::running(home)? else {
            let message = format!(
                "Daemon is not running for {}. Start with: paseo-daemon start --home {}",
                home.display(),
                quoted(home)
            );
            return Err(Failure::new(NOT_RUNNING, message));
        };
        if !now.is_same(daemon) {
            let (home, pid) = (home.display(), now.pid());
            let message = format!("Supervisor changed for {home}; refusing to follow PID {pid}.");
            return Err(Failure::new(REPLACED, message));
        }
        if let Some(listen) = now.listen {
            let owner = now.owner_endpoint.filter(|owner| !owner.is_empty());
            return Ok((listen, owner));
        }
        if Instant::now() >= deadline {
            return Err(not_ready(home, &now));
        }
        sleep(PAUSE).await;
    }
}

pub fn not_ready(home: &Path, daemon: &Instance) -> Failure {
    let message = format!(
        "Daemon PID {} remains running but is not ready for {}.\nLogs: {}\nStatus: paseo-daemon status --home {quoted}\nStop: paseo-daemon stop --home {quoted}",
        daemon.pid(),
        home.display(),
        log_of(home).display(),
        quoted = quoted(home),
    );
    Failure::new(NOT_READY, message)
}

/// The same for every command, also for those of Paseo.
fn client_id(home: &Path) -> std::io::Result<String> {
    let path = home.join("cli-client-id");
    let saved = files::read_optional(&path)?;
    let saved = saved.map(|id| id.trim().to_owned());
    if let Some(id) = saved.filter(|id| !id.is_empty()) {
        return Ok(id);
    }
    let id = format!("cid_{}", uuid::Uuid::new_v4().simple());
    files::private_folder(home)?;
    files::write_private(&path, &id)?;
    Ok(id)
}

fn hello(client_id: String, password: Option<String>) -> Value {
    let (platform, system) = match cfg!(target_os = "macos") {
        true => ("macos", "macOS"),
        false => ("linux", "Linux"),
    };
    let computer = rustix::system::uname();
    let name = computer.nodename().to_string_lossy();
    let name = name.strip_suffix(".local").unwrap_or(&name).trim();
    let name: String = name.chars().take(128).collect();
    let mut client = json!({ "appKind": "cli", "platform": platform, "osName": system });
    if !name.is_empty() {
        client["name"] = name.into();
    }
    let mut hello = json!({
        "type": "hello",
        "clientId": client_id,
        "clientType": "cli",
        "protocolVersion": 1,
        "appVersion": PASEO_VERSION,
        "clientInfo": client,
        "capabilities": { "hello_rejection": true, "evolvable_hello_rejection": true },
    });
    if let Some(password) = password {
        hello["auth"] = json!({ "kind": "password", "password": password });
    }
    hello
}

async fn open(address: Address, hello: Value) -> Result<Client, Failure> {
    let failed = |error: std::io::Error| Failure::new(UNREACHABLE, error.to_string());
    let stream: Box<dyn Transport> = match address {
        Address::Network { host, port } => {
            Box::new(TcpStream::connect((&*host, port)).await.map_err(failed)?)
        }
        Address::Socket(path) => Box::new(UnixStream::connect(path).await.map_err(failed)?),
    };
    let opened = tokio_tungstenite::client_async("ws://localhost/ws", stream).await;
    let (socket, _) = opened.map_err(|error| Failure::new(UNREACHABLE, error.to_string()))?;
    let mut client = Client {
        socket,
        info: Value::Null,
        is_open: true,
    };
    client.send(&hello).await?;
    loop {
        let mut frame = next(&mut client.socket).await?;
        if frame["type"] == "hello.rejected" {
            return Err(rejected(frame["reason"].as_str().unwrap_or_default()));
        }
        let payload = frame["message"]["payload"].take();
        if payload["status"] == "server_info" {
            client.info = payload;
            return Ok(client);
        }
    }
}

fn rejected(reason: &str) -> Failure {
    match reason {
        "password_required" => Failure::new("AUTH_REQUIRED", "Password required"),
        "incorrect_password" => Failure::new("AUTH_FAILED", "Incorrect password"),
        "incompatible_protocol" => Failure::new(UNREACHABLE, "Incompatible protocol version"),
        reason => Failure::new(UNREACHABLE, format!("Connection refused ({reason})")),
    }
}

async fn next(socket: &mut WebSocketStream<Box<dyn Transport>>) -> Result<Value, Failure> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                if let Ok(frame) = serde_json::from_str(&text) {
                    return Ok(frame);
                }
            }
            Some(Ok(Message::Close(Some(end)))) if !end.reason.is_empty() => {
                return Err(Failure::new(LOST, end.reason.to_string()));
            }
            Some(Ok(Message::Close(_))) | None => {
                return Err(Failure::new(LOST, "Connection lost"));
            }
            Some(Err(error)) => return Err(Failure::new(LOST, error.to_string())),
            Some(Ok(_)) => {}
        }
    }
}
