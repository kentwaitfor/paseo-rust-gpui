//! The Model Context Protocol over HTTP, as far as Paseo's own server speaks it with the agents:
//! every request is answered at once, and nothing else is sent. This is the older form of the
//! protocol, in which a client begins with `initialize`. Requests in the form from July 2026 go to
//! [`newer`].

mod newer;

use axum::http::{HeaderMap, StatusCode, header};
use serde_json::{Map, Value, json};

use super::{Failure, Toolbox, arguments, tools};
use newer::Form;

/// The newest comes first.
const VERSIONS: [&str; 5] = [
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
    "2024-10-07",
];

/// These also work on the agents of other daemons, so their results name the daemon.
const ACROSS: [&str; 9] = [
    "create_agent",
    "create_workspace",
    "list_workspaces",
    "inspect_workspace",
    "update_workspace",
    "send_agent_prompt",
    "get_agent_status",
    "get_agent_activity",
    "list_agents",
];

const BAD_REQUEST: i64 = -32600;
const NO_METHOD: i64 = -32601;
const WRONG_PARAMS: i64 = -32602;
const INTERNAL: i64 = -32603;
const NOT_VALID: &str = "Bad Request: the request body is not a valid JSON-RPC message";

/// An answer to one HTTP request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: StatusCode,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Empty,
    Json(String),
    /// Text for `text/event-stream`.
    Events(String),
    /// The same, but the client stays, in case there is more later.
    Listening(String),
}

/// Why a request got no result.
#[derive(Debug)]
struct Mistake {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl Mistake {
    fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    fn with(self, data: Value) -> Self {
        Self {
            data: Some(data),
            ..self
        }
    }

    fn written(self) -> Value {
        let mut error = json!({ "code": self.code, "message": self.message });
        if let Some(data) = self.data {
            error["data"] = data;
        }
        error
    }
}

/// Answers a POST request.
pub async fn answer(headers: &HeaderMap, body: &[u8], toolbox: &dyn Toolbox) -> Reply {
    let asked = match read(headers, body) {
        Ok(asked) => asked,
        Err(refused) => return refused,
    };
    let calls = match asked {
        Asked::Older(calls) => calls,
        Asked::Newer(message) => return newer::answer(headers, message, toolbox).await,
    };
    let mut events = String::new();
    for Call { id, method, params } in calls {
        let answer = match answer_one(&method, params, toolbox).await {
            Ok(result) => json!({ "result": result, "jsonrpc": "2.0", "id": id }),
            Err(mistake) => json!({ "jsonrpc": "2.0", "id": id, "error": mistake.written() }),
        };
        events += &format!("event: message\ndata: {answer}\n\n");
    }
    if events.is_empty() {
        return Reply {
            status: StatusCode::ACCEPTED,
            body: Body::Empty,
        };
    }
    Reply {
        status: StatusCode::OK,
        body: Body::Events(events),
    }
}

/// An error in the form that every client of the protocol reads.
pub fn refuse(status: StatusCode, code: i64, message: &str, id: &Value) -> Reply {
    refuse_for(status, Mistake::new(code, message), id)
}

fn refuse_for(status: StatusCode, mistake: Mistake, id: &Value) -> Reply {
    let body = json!({ "jsonrpc": "2.0", "error": mistake.written(), "id": id });
    Reply {
        status,
        body: Body::Json(body.to_string()),
    }
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let value = headers.get(name);
    value.and_then(|value| value.to_str().ok())
}

/// What a request asks for, in one of the two forms of the protocol.
enum Asked {
    Older(Vec<Call>),
    Newer(newer::Message),
}

struct Call {
    id: Value,
    method: String,
    params: Option<Value>,
}

/// The requests in a body. In the older form, notifications and answers need no answer, so they are
/// left out.
fn read(headers: &HeaderMap, body: &[u8]) -> Result<Asked, Reply> {
    let refuse = |status, code, message: &str, id: &Value| Err(refuse(status, code, message, id));
    let kind = header(headers, header::CONTENT_TYPE.as_str()).unwrap_or_default();
    let kind = kind.split(';').next().unwrap_or_default().trim();
    if !kind.eq_ignore_ascii_case("application/json") {
        let message = "Unsupported Media Type: Content-Type must be application/json";
        let status = StatusCode::UNSUPPORTED_MEDIA_TYPE;
        return refuse(status, -32000, message, &Value::Null);
    }
    let bad = StatusCode::BAD_REQUEST;
    let Ok(body) = serde_json::from_slice::<Value>(body) else {
        return refuse(bad, -32700, "Parse error: Invalid JSON", &Value::Null);
    };
    let messages = match body {
        Value::Array(messages) => {
            let wrong = if messages.is_empty() {
                Some("Bad Request: empty JSON-RPC batch")
            } else {
                // The first message that is wrong in either way counts.
                messages.iter().find_map(|message| match message {
                    _ if newer::is_claimed(message) => Some(newer::NO_BATCH),
                    _ if is_valid(message) => None,
                    _ => Some("Bad Request: JSON-RPC batch contains an invalid message"),
                })
            };
            if let Some(wrong) = wrong {
                return refuse(bad, BAD_REQUEST, wrong, &Value::Null);
            }
            messages
        }
        message if is_valid(&message) => match newer::sort(headers, message)? {
            Form::Newer(message) => return Ok(Asked::Newer(message)),
            Form::Older(message) => vec![message],
        },
        wrong => return refuse(bad, BAD_REQUEST, NOT_VALID, id_of(&wrong)),
    };
    let accepted = header(headers, header::ACCEPT.as_str()).unwrap_or_default();
    if !accepted.contains("application/json") || !accepted.contains("text/event-stream") {
        let message = "Not Acceptable: Client must accept both application/json and \
                       text/event-stream";
        return refuse(StatusCode::NOT_ACCEPTABLE, -32000, message, &Value::Null);
    }
    let begins = |message: &&Value| message["method"] == "initialize";
    if messages.len() > 1 && messages.iter().any(|message| begins(&message)) {
        let message = "Invalid Request: Only one initialization request is allowed";
        return refuse(bad, BAD_REQUEST, message, &Value::Null);
    }
    // The first request says in its body which version the client speaks.
    let version =
        header(headers, "mcp-protocol-version").filter(|version| !VERSIONS.contains(version));
    if let Some(version) = version
        && !messages.iter().any(|message| begins(&message))
    {
        let known = VERSIONS.join(", ");
        let message = format!(
            "Bad Request: Unsupported protocol version: {version} (supported versions: {known})"
        );
        return refuse(bad, -32000, &message, &Value::Null);
    }
    let calls = messages.into_iter().filter_map(|mut message| {
        let method = message["method"].as_str()?.to_owned();
        Some(Call {
            id: message.get_mut("id")?.take(),
            method,
            params: message.get_mut("params").map(Value::take),
        })
    });
    Ok(Asked::Older(calls.collect()))
}

/// The id that a refusal of this message carries. Only requests have one.
fn id_of(message: &Value) -> &Value {
    let id = Some(&message["id"]).filter(|id| id.is_string() || id.is_number());
    let id = id.filter(|_| message["method"].is_string());
    id.unwrap_or(&Value::Null)
}

/// Whether this is a request, a notification or an answer, without anything else in it.
fn is_valid(message: &Value) -> bool {
    let Some(fields) = message.as_object() else {
        return false;
    };
    let only = |names: &[&str]| fields.keys().all(|name| names.contains(&&**name));
    let id = fields.get("id").is_none_or(is_id);
    let form = if fields.contains_key("method") {
        only(&["jsonrpc", "id", "method", "params"])
            && fields["method"].is_string()
            && fields
                .get("params")
                .is_none_or(|params| params.is_object() && has_valid_meta(params))
    } else if fields.contains_key("result") {
        only(&["jsonrpc", "id", "result"])
            && fields.contains_key("id")
            && fields["result"].is_object()
            && has_valid_meta(&fields["result"])
    } else {
        let error = fields.get("error");
        only(&["jsonrpc", "id", "error"])
            && error.is_some_and(|error| error["code"].is_i64() && error["message"].is_string())
    };
    form && id
        && fields
            .get("jsonrpc")
            .is_some_and(|version| version == "2.0")
}

/// Text or a whole number.
fn is_id(value: &Value) -> bool {
    value.is_string() || value.is_i64() || value.is_u64()
}

fn has_valid_meta(fields: &Value) -> bool {
    let Some(meta) = fields.get("_meta") else {
        return true;
    };
    let task = meta.get("io.modelcontextprotocol/related-task");
    meta.is_object()
        && meta.get("progressToken").is_none_or(is_id)
        && task.is_none_or(|task| task["taskId"].is_string())
}

async fn answer_one(
    method: &str,
    params: Option<Value>,
    toolbox: &dyn Toolbox,
) -> Result<Value, Mistake> {
    match method {
        "ping" => Ok(json!({})),
        "initialize" => {
            let Some(params) = params else {
                return Err(Mistake::new(
                    INTERNAL,
                    wrong_kind("object", &["params"], None),
                ));
            };
            let asked = params["protocolVersion"].as_str();
            let version = asked.filter(|asked| VERSIONS.contains(asked));
            Ok(json!({
                "protocolVersion": version.unwrap_or(VERSIONS[0]),
                "capabilities": capabilities(),
                "serverInfo": this_server(),
            }))
        }
        "tools/list" => {
            let cursor = params.as_ref().and_then(|params| params.get("cursor"));
            if let Some(cursor) = cursor.filter(|cursor| !cursor.is_string()) {
                let mistake = wrong_kind("string", &["params", "cursor"], Some(cursor));
                return Err(Mistake::new(INTERNAL, mistake));
            }
            let tools = tools(toolbox.is_for_an_agent()).filter(|tool| toolbox.has(&tool.name));
            Ok(json!({ "tools": tools.collect::<Vec<_>>() }))
        }
        "tools/call" => use_tool(params, toolbox).await,
        _ => Err(Mistake::new(NO_METHOD, "Method not found")),
    }
}

fn capabilities() -> Value {
    json!({ "tools": { "listChanged": true } })
}

fn this_server() -> Value {
    json!({ "name": "agent-mcp", "version": "2.0.0" })
}

async fn use_tool(params: Option<Value>, toolbox: &dyn Toolbox) -> Result<Value, Mistake> {
    let wrong = |kind, path: &[&str], found| {
        let mistake = wrong_kind(kind, path, found);
        let message = format!("Invalid tools/call request: {mistake}");
        Err(Mistake::new(WRONG_PARAMS, message))
    };
    let Some(mut params) = params else {
        return wrong("object", &["params"], None);
    };
    let Some(name) = params["name"].as_str().map(str::to_owned) else {
        return wrong("string", &["params", "name"], params.get("name"));
    };
    let mut given = match params.get_mut("arguments").map(Value::take) {
        None => Map::new(),
        Some(Value::Object(given)) => given,
        Some(other) => return wrong("record", &["params", "arguments"], Some(&other)),
    };
    // What a server gave a client to bring back. This one never gives any.
    if params
        .get("requestState")
        .is_some_and(|state| !state.is_string())
    {
        let mistake = Mistake::new(WRONG_PARAMS, "Invalid or expired requestState");
        return Err(mistake.with(json!({ "reason": "invalid_request_state" })));
    }
    let tool = tools(toolbox.is_for_an_agent()).find(|tool| tool.name == name);
    let Some(tool) = tool.filter(|tool| toolbox.has(&tool.name)) else {
        return Err(Mistake::new(WRONG_PARAMS, format!("Tool {name} not found")));
    };
    if let Err(mistakes) = arguments::check(&name, &tool.input, &mut given) {
        let text = format!("Input validation error: Invalid arguments for tool {name}: {mistakes}");
        let content = json!([{ "type": "text", "text": text }]);
        return Ok(json!({ "content": content, "isError": true }));
    }
    if !ACROSS.contains(&&*name) {
        return Ok(match toolbox.call(&name, given).await {
            Ok(found) => told(found, false),
            Err(Failure { text, facts, .. }) => {
                let mut result = json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": true,
                });
                if let Some(facts) = facts {
                    result["structuredContent"] = facts;
                }
                result
            }
        });
    }
    let own = toolbox.server();
    let server = given.remove("serverId");
    let server = server.as_ref().and_then(Value::as_str).unwrap_or(own);
    if server != own {
        let error = format!("Unknown host {server}");
        let failure = json!({ "serverId": server, "error": error, "code": "host_unknown" });
        return Ok(told(failure, true));
    }
    Ok(match toolbox.call(&name, given).await {
        Ok(mut found) => {
            found["serverId"] = own.into();
            told(found, false)
        }
        Err(Failure { text, code, .. }) => {
            let mut failure = json!({ "serverId": own, "error": text });
            if let Some(code) = code {
                failure["code"] = code.into();
            }
            told(failure, true)
        }
    })
}

fn told(found: Value, failed: bool) -> Value {
    let content = json!([{ "type": "text", "text": for_model(&found) }]);
    let mut result = json!({ "content": content, "structuredContent": found });
    if failed {
        result["isError"] = true.into();
    }
    result
}

/// The result as text, which begins with the lengths of its lists.
fn for_model(found: &Value) -> String {
    let fields = found.as_object().into_iter().flatten();
    let counts = fields.filter_map(|(name, value)| {
        let items = value.as_array()?;
        Some(format!("{name}_count={}\n", items.len()))
    });
    let counts: String = counts.collect();
    let gap = if counts.is_empty() { "" } else { "\n" };
    format!("{counts}{gap}{found}")
}

/// What the original's checker says about one value of the wrong kind.
fn wrong_kind(expected: &str, path: &[&str], found: Option<&Value>) -> String {
    let received = found.map_or("undefined", arguments::kind_of);
    let mistake = json!([{
        "expected": expected,
        "code": "invalid_type",
        "path": path,
        "message": format!("Invalid input: expected {expected}, received {received}"),
    }]);
    // Indented by two spaces, as the original has it.
    format!("{mistake:#}")
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;
    use futures_util::future::BoxFuture;
    use serde::Deserialize;

    use super::super::TOOLS;
    use super::*;

    struct Empty;

    impl Toolbox for Empty {
        fn server(&self) -> &str {
            "srv_1"
        }

        fn is_for_an_agent(&self) -> bool {
            true
        }

        fn has(&self, tool: &str) -> bool {
            tool != "kill_agent"
        }

        fn call<'a>(
            &'a self,
            tool: &'a str,
            _: Map<String, Value>,
        ) -> BoxFuture<'a, Result<Value, Failure>> {
            let outcome = match tool {
                "list_agents" => Ok(json!({ "agents": [1, 2], "more": false })),
                _ => Err("nobody is here".to_owned().into()),
            };
            std::future::ready(outcome).boxed()
        }
    }

    /// What Paseo's own server answered.
    #[derive(Deserialize)]
    struct Recorded {
        name: String,
        headers: Map<String, Value>,
        request: Value,
        status: u16,
        body: String,
    }

    async fn ask(headers: &Map<String, Value>, request: &Value) -> (u16, String) {
        let mut sent = HeaderMap::new();
        for (name, value) in headers {
            let name: header::HeaderName = name.parse().unwrap();
            sent.insert(name, value.as_str().unwrap().parse().unwrap());
        }
        let reply = answer(&sent, request.to_string().as_bytes(), &Empty).await;
        let body = match reply.body {
            Body::Empty => String::new(),
            Body::Json(text) | Body::Events(text) | Body::Listening(text) => text,
        };
        (reply.status.as_u16(), body)
    }

    fn usual() -> Map<String, Value> {
        let headers = json!({
            "content-type": "application/json",
            "accept": "application/json, text/event-stream",
        });
        headers.as_object().unwrap().clone()
    }

    async fn result(method: &str, params: Value) -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let (status, body) = ask(&usual(), &request).await;
        assert_eq!(status, 200);
        let data = body.split_once("data: ").unwrap().1;
        serde_json::from_str::<Value>(data).unwrap()["result"].take()
    }

    #[tokio::test]
    async fn answers_are_the_same_as_paseos() {
        let all: Vec<Recorded> = serde_json::from_str(include_str!("recorded.json")).unwrap();
        assert!(all.len() > 150);
        for one in all {
            let found = ask(&one.headers, &one.request).await;
            assert_eq!(found, (one.status, one.body), "{}", one.name);
        }
    }

    #[tokio::test]
    async fn a_caller_sees_and_uses_its_own_tools() {
        let tools = result("tools/list", json!({})).await;
        let names = tools["tools"].as_array().unwrap().iter();
        let names: Vec<_> = names.map(|tool| tool["name"].as_str().unwrap()).collect();
        assert_eq!(names.len(), TOOLS.len() - 1);
        assert!(names.contains(&"send_agent_prompt") && !names.contains(&"kill_agent"));

        let found = result("tools/call", json!({ "name": "list_agents" })).await;
        let form = json!({ "agents": [1, 2], "more": false, "serverId": "srv_1" });
        let text = format!("agents_count=2\n\n{form}");
        let content = json!([{ "type": "text", "text": text }]);
        assert_eq!(
            found,
            json!({ "content": content, "structuredContent": form })
        );

        let params = json!({ "name": "get_agent_status", "arguments": { "agentId": "a" } });
        let failed = result("tools/call", params).await;
        let form = json!({ "serverId": "srv_1", "error": "nobody is here" });
        assert_eq!(
            (&failed["structuredContent"], &failed["isError"]),
            (&form, &json!(true))
        );
    }
}
