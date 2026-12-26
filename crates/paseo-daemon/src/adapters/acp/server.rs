//! One running program that speaks the Agent Client Protocol: JSON-RPC over stdin and stdout, one
//! message a line.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::adapters::child::Refusal;
use crate::adapters::program::{End, How, Language, Launch, Line, Program};
use crate::providers::ProviderError;

/// Long enough for everything, because the program ends if it hangs and the user closes the agent.
const ANSWER_LIMIT: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// How long the program has to end by itself.
const END_LIMIT: Duration = Duration::from_secs(2);
/// Requests from here on are answered with [`Incoming::Finished`], in their order among everything
/// else that the program says.
const IN_ORDER: u64 = 1 << 32;

const METHOD_NOT_FOUND: i64 = -32601;
const INTERNAL: i64 = -32603;
pub const INVALID_PARAMS: i64 = -32602;

/// What the program says.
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
    /// The answer to a request that [`Server::ask_in_order`] sent.
    Finished {
        number: u64,
        answer: Result<Value, Refusal>,
        /// Everything that the program said about an error.
        details: Option<String>,
    },
    /// The program ended. Always the last message.
    Ended(End),
}

/// Dropping it ends the process and everything it started.
pub struct Server {
    program: Program,
    in_order: AtomicU64,
}

/// How the user reads the program's errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Errors {
    /// With their details. Many programs say what is wrong only there.
    Explained,
    AsTold,
}

impl Server {
    /// Starts the program and introduces the port to it. Gives how the program introduces itself,
    /// too. Without `cwd`, the program runs in the daemon's own folder.
    pub async fn start(
        launch: &Launch,
        cwd: Option<&str>,
        capabilities: Value,
        errors: Errors,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Incoming>, Value), ProviderError> {
        let (server, mut incoming) = Self::spawn(launch, cwd, errors)?;
        let about = server.introduce(&mut incoming, capabilities).await?;
        Ok((server, incoming, about))
    }

    /// Only starts the program.
    pub fn spawn(
        launch: &Launch,
        cwd: Option<&str>,
        errors: Errors,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Incoming>), ProviderError> {
        let mut command = launch.command();
        if let Some(cwd) = cwd {
            command.current_dir(cwd);
        }
        let language = Language {
            name: "ACP agent",
            read: match errors {
                Errors::Explained => |message| read(message, explained),
                Errors::AsTold => |message| read(message, as_told),
            },
            ended: Incoming::Ended,
            lost: |_| Refusal::Ended,
        };
        // A folder that is gone looks the same.
        let started = Program::start(command, language)?;
        let missing = || ProviderError(format!("acp command '{}' not found", launch.name()));
        let (program, incoming) = started.ok_or_else(missing)?;
        let server = Self {
            program,
            in_order: AtomicU64::new(IN_ORDER),
        };
        Ok((server, incoming))
    }

    /// Introduces the port to the program. Gives how the program introduces itself.
    pub async fn introduce(
        &self,
        incoming: &mut mpsc::UnboundedReceiver<Incoming>,
        capabilities: Value,
    ) -> Result<Value, ProviderError> {
        let introduction = json!({
            "protocolVersion": 1,
            "clientCapabilities": capabilities,
            "clientInfo": {
                "name": "paseo_rust",
                "title": "Paseo Rust",
                "version": env!("CARGO_PKG_VERSION"),
            },
        });
        match self.ask("initialize", introduction).await {
            Ok(about) => Ok(about),
            Err(Refusal::Ended) => loop {
                match incoming.recv().await {
                    Some(Incoming::Ended(end)) => return Err(ended_early(&end)),
                    Some(_) => {}
                    None => return Err(failed(Refusal::Ended)),
                }
            },
            Err(error) => Err(failed(error)),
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
        let request = |id| request(id, method, &params);
        self.program.ask(limit, request).await
    }

    /// See [`Program::has_ended`].
    pub fn has_ended(&self) -> bool {
        self.program.has_ended()
    }

    /// The number of the next request of [`Self::ask_in_order`].
    pub fn next_number(&self) -> u64 {
        self.in_order.fetch_add(1, Ordering::Relaxed)
    }

    pub fn ask_in_order(&self, number: u64, method: &str, params: &Value) -> Result<(), Refusal> {
        self.program.send(&request(number, method, params))
    }

    pub fn tell(&self, method: &str, params: &Value) -> Result<(), Refusal> {
        let notice = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        self.program.send(&notice)
    }

    pub fn answer(&self, id: &Value, answer: Result<Value, Refused>) {
        let answer = match answer {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(refused) => {
                let error = refused.written();
                json!({ "jsonrpc": "2.0", "id": id, "error": error })
            }
        };
        if let Err(error) = self.program.send(&answer) {
            tracing::debug!(%error, "an ACP agent did not wait for an answer");
        }
    }

    pub async fn close(&self) {
        self.program.close(END_LIMIT).await;
    }
}

fn request(id: u64, method: &str, params: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// Why the daemon does not do what the program asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The daemon does not know this method.
    Unknown(String),
    Failed(String),
}

impl Refused {
    fn written(&self) -> Value {
        match self {
            Self::Unknown(method) => json!({
                "code": METHOD_NOT_FOUND,
                "message": format!("\"Method not found\": {method}"),
                "data": { "method": method },
            }),
            Self::Failed(why) => json!({
                "code": INTERNAL,
                "message": "Internal error",
                "data": { "details": why },
            }),
        }
    }
}

impl From<std::io::Error> for Refused {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

/// How the user reads that the program did not do something.
pub fn failed(refusal: Refusal) -> ProviderError {
    ProviderError(match refusal {
        Refusal::Refused { message, .. } => message,
        Refusal::Ended | Refusal::Lost(_) => "ACP agent disconnected".into(),
        Refusal::TimedOut => "The ACP agent did not answer in time".into(),
    })
}

/// How the user reads that the program is gone.
pub fn disconnected(end: &End) -> String {
    match describe(&end.how) {
        Some(how) => format!("ACP agent disconnected ({how})"),
        None => "ACP agent disconnected".into(),
    }
}

/// How the user reads that the program ended in the middle of a turn.
pub fn ended_in_turn(end: &End) -> String {
    let how = match &end.how {
        How::Code(code) => code.to_string(),
        how => match how.signal_name() {
            Some(name) => format!("null, {name}"),
            None => "null".into(),
        },
    };
    format!("ACP agent exited unexpectedly ({how})")
}

fn ended_early(end: &End) -> ProviderError {
    let how = describe(&end.how).unwrap_or_else(|| "exit code unknown".into());
    let error = format!(
        "ACP agent process exited before initialization completed ({how})\n{}",
        end.words
    );
    ProviderError(error.trim_end().into())
}

fn describe(how: &How) -> Option<String> {
    match how {
        How::Code(code) => Some(format!("exit code {code}")),
        How::Signal(number) => {
            let name = how.signal_name().unwrap_or_else(|| number.to_string());
            Some(format!("signal {name}"))
        }
        How::Unknown(_) => None,
    }
}

fn read(mut message: Value, told: fn(&Value) -> String) -> Line<Incoming> {
    if !message.is_object() {
        return Line::Unknown;
    }
    let params = message["params"].take();
    let method = message["method"].as_str().map(str::to_owned);
    let id = message.get("id").filter(|id| !id.is_null()).cloned();
    match (method, id) {
        (Some(method), Some(id)) => Line::News(Incoming::Request { id, method, params }),
        (Some(method), None) => Line::News(Incoming::Notice { method, params }),
        (None, Some(id)) => {
            let answer = match message.get("error") {
                Some(error) => Err(Refusal::Refused {
                    code: error["code"].as_i64().unwrap_or_default(),
                    message: told(error),
                }),
                None => Ok(message["result"].take()),
            };
            // Some programs send the number back as text.
            let number = id.as_u64().or_else(|| id.as_str()?.parse().ok());
            match number {
                Some(number) if number >= IN_ORDER => {
                    let details = message.get("error").map(|error| details(error, told));
                    Line::News(Incoming::Finished {
                        number,
                        answer,
                        details,
                    })
                }
                Some(number) => Line::Reply(number, answer),
                None => Line::Unknown,
            }
        }
        (None, None) => Line::Unknown,
    }
}

/// Everything that the program said about an error.
fn details(error: &Value, told: fn(&Value) -> String) -> String {
    let mut details = format!("{} | code={}", told(error), error["code"]);
    if let Some(data) = error.get("data") {
        details.push_str(&format!(" | data={data}"));
    }
    details
}

fn as_told(error: &Value) -> String {
    error["message"].as_str().unwrap_or_default().into()
}

/// The error with its details. Programs often say what is wrong only there.
fn explained(error: &Value) -> String {
    let message = error["message"].as_str().unwrap_or_default();
    match detail(&error["data"]) {
        Some(detail) if detail != message => format!("{message}: {detail}"),
        _ => message.into(),
    }
}

fn detail(data: &Value) -> Option<&str> {
    let filled = |text: &'_ Value| -> bool { text.as_str().is_some_and(|t| !t.trim().is_empty()) };
    if data.is_string() {
        return data.as_str().map(str::trim).filter(|text| !text.is_empty());
    }
    let names = ["details", "errorMessage", "message", "detail", "title"];
    let found = names.iter().find(|name| filled(&data[**name]));
    match found {
        Some(name) => data[*name].as_str().map(str::trim),
        None => detail(data.get("error")?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_is_told_with_its_details() {
        let cases = [
            (json!("  why "), "Bad: why"),
            (json!({ "details": " ", "message": "why" }), "Bad: why"),
            (
                json!({ "error": { "error": { "title": "why" } } }),
                "Bad: why",
            ),
            (json!({ "details": "Bad" }), "Bad"),
            (json!(["why"]), "Bad"),
            (Value::Null, "Bad"),
        ];
        for (data, want) in cases {
            let error = json!({ "code": 1, "message": "Bad", "data": data });
            assert_eq!(explained(&error), want, "{error}");
        }
    }

    #[test]
    fn a_number_can_come_back_as_text() {
        let Line::Reply(7, Ok(answer)) = read(json!({ "id": "7", "result": 1 }), explained) else {
            panic!("no reply")
        };
        assert_eq!(answer, 1);
        let late = json!({ "id": IN_ORDER, "error": { "code": 5, "message": "x" } });
        assert!(matches!(
            read(late, explained),
            Line::News(Incoming::Finished {
                number: IN_ORDER,
                answer: Err(_),
                ..
            })
        ));
        assert!(matches!(read(json!([1]), explained), Line::Unknown));
        assert!(matches!(
            read(json!({ "id": "x" }), explained),
            Line::Unknown
        ));
    }

    #[test]
    fn an_end_is_told_in_paseos_words() {
        let end = |how| End {
            name: "ACP agent",
            how,
            words: "no key".into(),
        };
        assert_eq!(
            disconnected(&end(How::Signal(9))),
            "ACP agent disconnected (signal SIGKILL)"
        );
        assert_eq!(
            disconnected(&end(How::Code(1))),
            "ACP agent disconnected (exit code 1)"
        );
        let in_turn = ended_in_turn(&end(How::Signal(15)));
        assert_eq!(in_turn, "ACP agent exited unexpectedly (null, SIGTERM)");
        assert_eq!(
            ended_in_turn(&end(How::Code(0))),
            "ACP agent exited unexpectedly (0)"
        );
        let early =
            "ACP agent process exited before initialization completed (exit code 1)\nno key";
        assert_eq!(ended_early(&end(How::Code(1))).0, early);
    }
}
