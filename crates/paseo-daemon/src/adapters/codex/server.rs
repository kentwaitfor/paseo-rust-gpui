//! One `codex app-server` process. It speaks JSON-RPC over stdin and stdout, one message a line
//! and without the usual `jsonrpc` field.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::adapters::child::Refusal;
use crate::adapters::program::{self, End, How, Language, Launch, Line, Program};
use crate::providers::ProviderError;

/// As long as Paseo waits. A new conversation starts its tool servers first, which can take long.
const ANSWER_LIMIT: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// How long a turn may take to accept a message, as in Paseo.
pub const TURN_LIMIT: Duration = Duration::from_secs(90);
/// How long the server has to save and end by itself.
const END_LIMIT: Duration = Duration::from_secs(3);
const METHOD_NOT_FOUND: i32 = -32601;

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
pub struct Server(Program);

/// `None` if Codex is not installed.
pub fn installed<T>(started: std::io::Result<T>) -> Result<Option<T>, ProviderError> {
    program::installed("Codex", started)
}

impl Server {
    /// Starts the server and introduces the port to it.
    pub async fn start(
        launch: &Launch,
        arguments: &[String],
    ) -> Result<Option<(Self, mpsc::UnboundedReceiver<Incoming>)>, ProviderError> {
        let mut command = launch.command();
        command.arg("app-server").args(arguments);
        let language = Language {
            name: "Codex app-server",
            read,
            ended: |end| Incoming::Ended(told(&end)),
            lost: |end| Refusal::Lost(told(end)),
        };
        let Some((program, incoming)) = Program::start(command, language)? else {
            return Ok(None);
        };
        let server = Self(program);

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
        let ready = json!({ "method": "initialized", "params": {} });
        server.0.send(&ready)?;
        Ok(Some((server, incoming)))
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
        let request = |id| json!({ "id": id, "method": method, "params": params });
        self.0.ask(limit, request).await
    }

    pub fn answer(&self, id: &Value, result: Value) -> Result<(), Refusal> {
        self.0.send(&json!({ "id": id, "result": result }))
    }

    /// Codex takes this as a refusal, so nothing runs and nothing hangs.
    pub fn refuse(&self, id: &Value) -> Result<(), Refusal> {
        let error = json!({ "code": METHOD_NOT_FOUND, "message": "not supported" });
        self.0.send(&json!({ "id": id, "error": error }))
    }

    /// See [`Program::is_asked`].
    pub fn is_asked(&self) -> bool {
        self.0.is_asked()
    }

    /// See [`Program::has_ended`].
    pub fn has_ended(&self) -> bool {
        self.0.has_ended()
    }

    /// Ends the server's input, which makes it save and end.
    pub async fn close(&self) {
        self.0.close(END_LIMIT).await;
    }
}

impl From<Refusal> for ProviderError {
    fn from(refusal: Refusal) -> Self {
        Self(match refusal {
            Refusal::Refused { message, .. } => message,
            Refusal::Ended => "Codex app-server client is closed".into(),
            Refusal::Lost(why) => why,
            Refusal::TimedOut => "Codex did not answer in time".into(),
        })
    }
}

/// How the server ended, in Paseo's words.
fn told(end: &End) -> String {
    let how = match (&end.how, end.how.signal_name()) {
        (How::Code(0), _) => String::new(),
        (How::Code(code), _) => format!(" with code {code} and signal null"),
        (_, signal) => {
            let signal = signal.as_deref().unwrap_or("null");
            format!(" with code null and signal {signal}")
        }
    };
    let told = format!("Codex app-server exited{how}\n{}", end.words);
    told.trim().to_owned()
}

fn read(mut message: Value) -> Line<Incoming> {
    let params = message["params"].take();
    let method = message["method"].as_str().map(str::to_owned);
    let id = message.get("id").cloned();
    match (method, id) {
        (Some(method), Some(id)) => Line::News(Incoming::Request { id, method, params }),
        (Some(method), None) => Line::News(Incoming::Notice { method, params }),
        (None, id) => {
            let answer = match message.get("error") {
                Some(error) => Err(Refusal::Refused {
                    code: error["code"].as_i64().unwrap_or_default(),
                    message: error["message"].as_str().unwrap_or_default().into(),
                }),
                None => Ok(message["result"].take()),
            };
            match id.as_ref().and_then(Value::as_u64) {
                Some(id) => Line::Reply(id, answer),
                None => Line::Unknown,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_is_told_as_paseo_tells_it() {
        let told = |how, words: &str| {
            told(&End {
                name: "Codex app-server",
                how,
                words: words.into(),
            })
        };
        assert_eq!(told(How::Code(0), ""), "Codex app-server exited");
        assert_eq!(
            told(How::Code(3), "bad config\nsecond line"),
            "Codex app-server exited with code 3 and signal null\nbad config\nsecond line"
        );
        assert_eq!(
            told(How::Signal(9), ""),
            "Codex app-server exited with code null and signal SIGKILL"
        );
    }
}
