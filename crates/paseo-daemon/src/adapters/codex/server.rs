//! One `codex app-server` process. It speaks JSON-RPC over stdin and stdout, one message a line
//! and without the usual `jsonrpc` field.

use std::io::ErrorKind;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustix::process::Pid;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;

use crate::adapters::child::{ProcessGroup, Refusal, Replies, lock};
use crate::providers::ProviderError;

/// Enough for a server that reads a large project's settings first.
const ANSWER_LIMIT: Duration = Duration::from_secs(90);
/// How long the server has to save and end by itself.
const END_LIMIT: Duration = Duration::from_secs(3);
const METHOD_NOT_FOUND: i32 = -32601;

/// About the daemon and the program that started it. An agent must not take them for its own.
const FOREIGN: [&str; 8] = [
    "PASEO_NODE_ENV",
    "PASEO_DESKTOP_MANAGED",
    "PASEO_SUPERVISED",
    "ELECTRON_RUN_AS_NODE",
    "ELECTRON_NO_ATTACH_CONSOLE",
    "ESBUILD_BINARY_PATH",
    "CLAUDECODE",
    "CLAUDE_CODE_SSE_PORT",
];

/// What the server says by itself.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// Waits for [`Server::answer`] with this id.
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notice {
        method: String,
        params: Value,
    },
    /// The program ended. Always the last message.
    Ended(String),
}

/// Dropping it ends the process and everything it started.
pub struct Server {
    outgoing: Mutex<Option<mpsc::UnboundedSender<String>>>,
    replies: Arc<Replies>,
    group: Arc<ProcessGroup>,
}

pub fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    for name in FOREIGN {
        command.env_remove(name);
    }
    command
}

/// `None` if Codex is not installed.
pub fn installed<T>(started: std::io::Result<T>) -> Result<Option<T>, ProviderError> {
    match started {
        Ok(started) => Ok(Some(started)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(ProviderError(format!("Codex cannot start: {error}"))),
    }
}

impl Server {
    /// Starts the server and introduces the port to it.
    pub async fn start(
        program: &str,
        arguments: &[String],
    ) -> Result<Option<(Self, mpsc::UnboundedReceiver<Incoming>)>, ProviderError> {
        let mut command = command(program);
        command.arg("app-server").args(arguments);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command.kill_on_drop(true).process_group(0);
        let Some(mut child) = installed(command.spawn())? else {
            return Ok(None);
        };
        let id = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
        let parts = (
            id,
            child.stdin.take(),
            child.stdout.take(),
            child.stderr.take(),
        );
        let (Some(id), Some(stdin), Some(stdout), Some(stderr)) = parts else {
            return Err(ProviderError("Codex ended at once".into()));
        };
        let (outgoing, lines) = mpsc::unbounded_channel();
        let (sender, incoming) = mpsc::unbounded_channel();
        let server = Self {
            outgoing: Mutex::new(Some(outgoing)),
            replies: Arc::default(),
            group: Arc::new(ProcessGroup::new(id)),
        };
        tokio::spawn(write_lines(stdin, lines));
        let errors = tokio::spawn(last_words(stderr));
        let (replies, group) = (Arc::clone(&server.replies), Arc::clone(&server.group));
        tokio::spawn(async move {
            read_lines(stdout, &replies, &sender).await;
            // Its commands are found through it, so they are looked up while it can still be there.
            group.note_descendants();
            let why = reason(child, errors.await.unwrap_or_default()).await;
            replies.close();
            group.wait_until_gone(Duration::ZERO).await;
            // Nobody listens any more if the agent closed.
            drop(sender.send(Incoming::Ended(why)));
        });

        // OpenAI asks a client to give its own name. Paseo gives one of Codex's own instead, so
        // that its requests are not counted as Paseo's.
        let client = json!({
            "name": "paseo_rust",
            "title": "Paseo Rust",
            "version": env!("CARGO_PKG_VERSION"),
        });
        // Paseo's modes, speeds and background commands are all behind this switch.
        let can = json!({ "experimentalApi": true, "mcpServerOpenaiFormElicitation": true });
        let introduction = json!({ "clientInfo": client, "capabilities": can });
        server.ask("initialize", introduction).await?;
        server.send(&json!({ "method": "initialized", "params": {} }))?;
        Ok(Some((server, incoming)))
    }

    fn send(&self, message: &Value) -> Result<(), Refusal> {
        let outgoing = lock(&self.outgoing);
        let sent = outgoing
            .as_ref()
            .map(|lines| lines.send(format!("{message}\n")));
        match sent {
            Some(Ok(())) => Ok(()),
            Some(Err(_)) | None => Err(Refusal::Ended),
        }
    }

    pub async fn ask(&self, method: &str, params: Value) -> Result<Value, Refusal> {
        self.ask_within(ANSWER_LIMIT, method, params).await
    }

    pub async fn ask_within(
        &self,
        limit: Duration,
        method: &str,
        params: Value,
    ) -> Result<Value, Refusal> {
        let (id, reply) = self.replies.expect()?;
        self.send(&json!({ "id": id, "method": method, "params": params }))?;
        reply.wait(limit).await
    }

    pub fn answer(&self, id: &Value, result: Value) -> Result<(), Refusal> {
        self.send(&json!({ "id": id, "result": result }))
    }

    /// Codex takes this as a refusal, so nothing runs and nothing hangs.
    pub fn refuse(&self, id: &Value) -> Result<(), Refusal> {
        let error = json!({ "code": METHOD_NOT_FOUND, "message": "not supported" });
        self.send(&json!({ "id": id, "error": error }))
    }

    /// Ends the server's input, which makes it save and end.
    pub async fn close(&self) {
        let group = Arc::clone(&self.group);
        // `ps` takes a moment.
        let noted = tokio::task::spawn_blocking(move || group.note_descendants()).await;
        if let Err(error) = noted {
            tracing::error!(%error, "a provider's commands were not looked up");
        }
        lock(&self.outgoing).take();
        self.group.wait_until_gone(END_LIMIT).await;
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.group.kill();
    }
}

impl From<Refusal> for ProviderError {
    fn from(refusal: Refusal) -> Self {
        Self(match refusal {
            Refusal::Refused { message, .. } => message,
            Refusal::Ended => "The Codex server ended".into(),
            Refusal::TimedOut => "Codex did not answer in time".into(),
        })
    }
}

/// Ends the server's input when the last sender is gone. If the server is gone instead, reading
/// from it reports that.
async fn write_lines(mut stdin: ChildStdin, mut lines: mpsc::UnboundedReceiver<String>) {
    while let Some(line) = lines.recv().await {
        if stdin.write_all(line.as_bytes()).await.is_err() {
            return;
        }
    }
}

async fn read_lines(
    stdout: ChildStdout,
    replies: &Replies,
    incoming: &mpsc::UnboundedSender<Incoming>,
) {
    let mut lines = BufReader::new(stdout).lines();
    loop {
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(%error, "Codex cannot be read");
                return;
            }
        };
        match serde_json::from_str(&line) {
            Ok(message) => receive(message, replies, incoming),
            Err(error) => tracing::warn!(%error, "Codex sent an unreadable line"),
        }
    }
}

fn receive(mut message: Value, replies: &Replies, incoming: &mpsc::UnboundedSender<Incoming>) {
    let params = message["params"].take();
    let method = message["method"].as_str().map(str::to_owned);
    let id = message.get("id").cloned();
    let news = match (method, id) {
        (Some(method), Some(id)) => Incoming::Request { id, method, params },
        (Some(method), None) => Incoming::Notice { method, params },
        (None, id) => {
            let answer = match message.get("error") {
                Some(error) => Err(Refusal::Refused {
                    code: error["code"].as_i64().unwrap_or_default(),
                    message: error["message"].as_str().unwrap_or_default().into(),
                }),
                None => Ok(message["result"].take()),
            };
            if let Some(id) = id.as_ref().and_then(Value::as_u64) {
                replies.deliver(id, answer);
            }
            return;
        }
    };
    // Nobody listens to a server that is only asked for its models.
    drop(incoming.send(news));
}

/// Keeps the end of what the server writes for people, for when it fails.
async fn last_words(stderr: ChildStderr) -> String {
    const KEPT: usize = 20;
    let mut kept = std::collections::VecDeque::new();
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        tracing::debug!(line, "Codex");
        if kept.len() == KEPT {
            kept.pop_front();
        }
        kept.push_back(line);
    }
    Vec::from(kept).join("\n")
}

async fn reason(mut child: Child, words: String) -> String {
    let how = match child.wait().await {
        Ok(status) => status.to_string(),
        Err(error) => error.to_string(),
    };
    format!("Codex app-server ended ({how})\n{words}")
        .trim_end()
        .to_owned()
}
