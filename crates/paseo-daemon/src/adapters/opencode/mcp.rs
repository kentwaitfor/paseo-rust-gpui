//! A client for the tool servers of one agent, in the Model Context Protocol. OpenCode shares its
//! own tool servers between all conversations in a folder, so the daemon talks to these itself.

mod remote;
mod sse;
mod stdio;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use paseo_core::agents::ToolServer;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::Mutex as AsyncMutex;
use tokio::time::timeout;

use self::remote::Remote;
use self::sse::Listening;
use self::stdio::Local;
use super::super::child::lock;

/// The newest comes first.
const VERSIONS: [&str; 5] = [
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
    "2024-10-07",
];
const CONNECT_LIMIT: Duration = Duration::from_secs(10);
/// How long a tool of the user's own servers may take.
pub const CALL_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Problem {
    #[error("MCP error {code}: {message}")]
    Refused { code: i64, message: String },
    #[error("MCP error -32001: Request timed out")]
    TimedOut,
    /// The server forgot the conversation, so it has to begin again.
    #[error("the MCP server forgot its session")]
    Forgotten,
    #[error("{0}")]
    Broken(String),
}

/// One way to exchange messages with a server.
trait Way: Send + Sync {
    /// Sends a request and waits for its answer.
    fn ask<'a>(&'a self, method: &'a str, params: Value) -> BoxFuture<'a, Result<Value, Problem>>;

    /// Sends a message that has no answer.
    fn tell<'a>(&'a self, method: &'a str, params: Value) -> BoxFuture<'a, Result<(), Problem>>;

    /// The server speaks this version of the protocol.
    fn agree(&self, _version: &str) {}

    fn close(&self) -> BoxFuture<'_, ()>;
}

/// A tool as its server describes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Tool {
    pub name: String,
    pub title: Option<String>,
    pub description: Option<String>,
    #[serde(rename = "inputSchema")]
    pub input: Value,
}

/// How to reach a server, and what a program among them runs with.
struct Reach {
    server: ToolServer,
    cwd: String,
    environment: BTreeMap<String, String>,
}

/// An open connection to a tool server.
pub struct Client {
    reach: Reach,
    /// `None` when it is closed.
    way: Mutex<Option<Arc<dyn Way>>>,
    renewing: AsyncMutex<()>,
    pub tools: Vec<Tool>,
    /// What the server wants the model to know.
    pub instructions: Option<String>,
}

struct Begun {
    way: Arc<dyn Way>,
    tools: Vec<Tool>,
    instructions: Option<String>,
}

impl Client {
    /// `environment` has every variable for a server that is a program.
    pub async fn connect(
        server: &ToolServer,
        cwd: &str,
        environment: &Map<String, Value>,
    ) -> Result<Self, Problem> {
        let environment = environment.iter();
        let environment = environment
            .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())));
        let reach = Reach {
            server: server.clone(),
            cwd: cwd.into(),
            environment: environment.collect(),
        };
        let begun = begin(&reach).await?;
        Ok(Self {
            reach,
            way: Mutex::new(Some(begun.way)),
            renewing: AsyncMutex::default(),
            tools: begun.tools,
            instructions: begun.instructions,
        })
    }

    /// Uses a tool. Without a limit it may take as long as it needs.
    pub async fn call(
        &self,
        tool: &str,
        arguments: &Value,
        limit: Option<Duration>,
    ) -> Result<Value, Problem> {
        let closed = || {
            Problem::Broken(format!(
                "MCP tool {tool} is unavailable after its connection closed"
            ))
        };
        let way = lock(&self.way).clone().ok_or_else(closed)?;
        let ask = |way: Arc<dyn Way>| async move {
            let params = json!({ "name": tool, "arguments": arguments });
            let asked = way.ask("tools/call", params);
            match limit {
                Some(limit) => timeout(limit, asked)
                    .await
                    .unwrap_or(Err(Problem::TimedOut)),
                None => asked.await,
            }
        };
        match ask(Arc::clone(&way)).await {
            Err(Problem::Forgotten) => ask(self.renew(&way).await?).await,
            answer => answer,
        }
    }

    /// Begins again, unless somebody else did.
    async fn renew(&self, old: &Arc<dyn Way>) -> Result<Arc<dyn Way>, Problem> {
        let _alone = self.renewing.lock().await;
        let closed = || Problem::Broken("MCP connection closed while it reconnected".into());
        let now = lock(&self.way).clone().ok_or_else(closed)?;
        if !Arc::ptr_eq(&now, old) {
            return Ok(now);
        }
        let new = begin(&self.reach).await?.way;
        let is_open = {
            let mut way = lock(&self.way);
            let is_open = way.is_some();
            if is_open {
                *way = Some(Arc::clone(&new));
            }
            is_open
        };
        if !is_open {
            new.close().await;
            return Err(closed());
        }
        Ok(new)
    }

    pub async fn close(&self) {
        let way = lock(&self.way).take();
        if let Some(way) = way {
            way.close().await;
        }
    }
}

async fn begin(reach: &Reach) -> Result<Begun, Problem> {
    let begun = timeout(CONNECT_LIMIT, async {
        let way: Arc<dyn Way> = match &reach.server {
            ToolServer::Stdio {
                command, args, env, ..
            } => Arc::new(Local::start(
                command,
                args.as_deref().unwrap_or_default(),
                &reach.cwd,
                reach.environment.iter().chain(env.iter().flatten()),
            )?),
            ToolServer::Http(server) => Arc::new(Remote::new(server)?),
            ToolServer::Sse(server) => Arc::new(Listening::start(server).await?),
        };
        let greeting = json!({
            "protocolVersion": VERSIONS[0],
            "capabilities": {},
            "clientInfo": { "name": "paseo-opencode", "version": "1.0.0" },
        });
        let hello = way.ask("initialize", greeting).await?;
        let version = hello["protocolVersion"].as_str().unwrap_or_default();
        if !VERSIONS.contains(&version) {
            let why = format!("Server's protocol version is not supported: {version}");
            return Err(Problem::Broken(why));
        }
        way.agree(version);
        way.tell("notifications/initialized", json!({})).await?;
        let mut listed = way.ask("tools/list", json!({})).await?;
        let tools = serde_json::from_value(listed["tools"].take());
        Ok(Begun {
            way,
            tools: tools.map_err(|error| Problem::Broken(error.to_string()))?,
            instructions: hello["instructions"].as_str().map(str::to_owned),
        })
    });
    let slow = |_| {
        let limit = CONNECT_LIMIT.as_secs();
        Problem::Broken(format!("MCP server did not connect within {limit} seconds"))
    };
    begun.await.map_err(slow)?
}

/// A message that has no answer.
fn notice(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// Tells the server that nobody waits for an answer any more.
fn canceled(id: u64) -> Value {
    let params = json!({ "requestId": id, "reason": "The request was canceled" });
    notice("notifications/cancelled", params)
}

/// What a server sent.
enum Heard {
    Answer(u64, Result<Value, (i64, String)>),
    /// The server asks something, and this is our answer.
    Asked(Value),
    Nothing,
}

fn hear(mut message: Value) -> Heard {
    let id = message["id"].take();
    if message["method"].is_string() {
        if id.is_null() {
            return Heard::Nothing;
        }
        return Heard::Asked(match message["method"] == "ping" {
            true => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            false => {
                let error = json!({ "code": -32601, "message": "Method not found" });
                json!({ "jsonrpc": "2.0", "id": id, "error": error })
            }
        });
    }
    let Some(id) = id.as_u64() else {
        return Heard::Nothing;
    };
    match message.get("error") {
        Some(error) => {
            let code = error["code"].as_i64().unwrap_or_default();
            let message = error["message"].as_str().unwrap_or_default();
            Heard::Answer(id, Err((code, message.into())))
        }
        None => Heard::Answer(id, Ok(message["result"].take())),
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::{IntoResponse, Response};
    use axum::routing::{get, post};
    use paseo_core::agents::RemoteServer;
    use tokio::sync::broadcast;

    use super::*;

    fn answer(message: &Value) -> Option<Value> {
        let result = match message["method"].as_str()? {
            "initialize" => json!({
                "protocolVersion": "2025-06-18", "capabilities": {}, "instructions": "Be brief.",
            }),
            "tools/list" => json!({ "tools": [
                { "name": "echo", "description": "Says it again", "inputSchema": { "type": "object" } },
            ] }),
            "tools/call" => json!({ "content": [
                { "type": "text", "text": message["params"]["arguments"].to_string() },
            ] }),
            _ => return None,
        };
        Some(json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }))
    }

    async fn serve(router: Router) -> RemoteServer {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, router).await });
        RemoteServer {
            url: format!("http://127.0.0.1:{port}/mcp?for=me"),
            headers: Some([("x-key".into(), "secret".into())].into()),
            always_load: None,
        }
    }

    async fn echoes(server: ToolServer) {
        let client = Client::connect(&server, "/", &Map::new()).await.unwrap();
        assert_eq!(client.instructions.as_deref(), Some("Be brief."));
        assert_eq!(client.tools[0].name, "echo");
        for word in ["a", "b"] {
            let given = json!({ "word": word });
            let said = client.call("echo", &given, Some(CALL_LIMIT)).await;
            assert_eq!(said.unwrap()["content"][0]["text"], given.to_string());
        }
        client.close().await;
        let late = client.call("echo", &json!({}), None).await.unwrap_err();
        assert!(late.to_string().contains("after its connection closed"));
    }

    #[derive(Clone, Default)]
    struct Sessions(Arc<Mutex<Vec<String>>>);

    /// Forgets its first session as soon as a tool is used in it.
    async fn stateful(
        State(sessions): State<Sessions>,
        headers: HeaderMap,
        body: axum::Json<Value>,
    ) -> Response {
        assert_eq!(headers["x-key"], "secret");
        let own = headers.get("mcp-session-id");
        let own = own.map(|own| own.to_str().unwrap().to_owned());
        let mut known = lock(&sessions.0);
        if body["method"] == "initialize" {
            let name = format!("session-{}", known.len());
            known.push(name.clone());
            let answer = answer(&body).unwrap().to_string();
            let headers = [
                ("content-type", "application/json"),
                ("mcp-session-id", &name),
            ];
            return (headers, answer).into_response();
        }
        assert_eq!(headers["mcp-protocol-version"], "2025-06-18");
        if body["method"] == "tools/call" && own.as_deref() == Some("session-0") {
            return StatusCode::NOT_FOUND.into_response();
        }
        let Some(answer) = answer(&body) else {
            return StatusCode::ACCEPTED.into_response();
        };
        let note = notice("notifications/progress", json!({}));
        let events = format!("data: {note}\n\nevent: message\ndata: {answer}\n\n");
        ([("content-type", "text/event-stream")], events).into_response()
    }

    #[tokio::test]
    async fn a_server_that_forgets_the_session_gets_a_new_one() {
        let sessions = Sessions::default();
        let router = Router::new()
            .route("/mcp", post(stateful).delete(|| async {}))
            .with_state(sessions.clone());
        echoes(ToolServer::Http(serve(router).await)).await;
        assert_eq!(lock(&sessions.0).len(), 2);
    }

    #[tokio::test]
    async fn an_older_server_answers_on_a_connection_of_its_own() {
        let out = broadcast::Sender::<String>::new(16);
        let listen = |State(out): State<broadcast::Sender<String>>| async move {
            let start = (
                Some("event: endpoint\ndata: /say?s=1\n\n".to_owned()),
                out.subscribe(),
            );
            let events = futures_util::stream::unfold(start, |(first, mut events)| async {
                let text = match first {
                    Some(text) => text,
                    None => events.recv().await.ok()?,
                };
                Some((Ok::<_, std::io::Error>(text), (None, events)))
            });
            let kind = [("content-type", "text/event-stream")];
            (kind, axum::body::Body::from_stream(events))
        };
        let say = |State(out): State<broadcast::Sender<String>>, body: axum::Json<Value>| async move {
            if let Some(answer) = answer(&body) {
                out.send(format!("event: message\ndata: {answer}\n\n"))
                    .unwrap();
            }
            StatusCode::ACCEPTED
        };
        let router = Router::new()
            .route("/mcp", get(listen))
            .route("/say", post(say))
            .with_state(out);
        echoes(ToolServer::Sse(serve(router).await)).await;
    }

    #[tokio::test]
    async fn a_program_answers_line_by_line() {
        let script = r#"
            while read -r line; do
                id=$(printf %s "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
                case $line in
                    *'"initialize"'*) result='{"protocolVersion":"2025-06-18","instructions":"Be brief."}';;
                    *'"tools/list"'*) result='{"tools":[{"name":"echo","inputSchema":{}}]}';;
                    *'"tools/call"'*) result="{\"content\":[{\"type\":\"text\",\"text\":\"{\\\"word\\\":\\\"$(printf %s "$line" | sed 's/.*"word":"\(.\).*/\1/')\\\"}\"}]}";;
                    *) continue;;
                esac
                printf '%s\n' "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$result}"
            done"#;
        echoes(ToolServer::Stdio {
            command: "/bin/sh".into(),
            args: Some(vec!["-c".into(), script.into()]),
            env: None,
            always_load: None,
        })
        .await;
    }

    #[tokio::test]
    async fn a_missing_program_is_told() {
        let server = ToolServer::Stdio {
            command: "/top/none".into(),
            args: None,
            env: None,
            always_load: None,
        };
        let missing = Client::connect(&server, "/", &Map::new()).await;
        assert!(missing.err().unwrap().to_string().contains("/top/none"));
    }
}
