//! What Paseo's plugin asks of the daemon while OpenCode works: which tools an agent has, to run
//! one, and to make a helper ready. Only this machine reaches it, and only with a secret.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use hyper::Method;
use paseo_core::agents::{ToolServer, ToolServers};
use paseo_core::timeline::McpTool;
use serde_json::{Map, Value, json};
use tokio::task::AbortHandle;

use super::super::child::lock;
use super::http::Api;
use super::mcp::{CALL_LIMIT, Client, Problem, Tool};
use super::options::server_tool;
use crate::providers::ProviderError;

/// The server of the daemon's own tools. The plugin gives them this name, too.
const OWN: &str = "paseo";
/// More than this is refused.
const LARGEST: usize = 1024 * 1024;

/// The tools of one conversation.
#[derive(Default)]
pub struct Tools {
    /// The daemon's own.
    own: Option<Client>,
    servers: Vec<(String, Client)>,
    /// The tools of the servers by OpenCode's names, each with the place of its server.
    names: HashMap<String, (usize, String)>,
}

impl Tools {
    /// Connects to every server. If one of them fails, none stays.
    pub async fn connect(
        servers: ToolServers,
        cwd: &str,
        environment: &Map<String, Value>,
    ) -> Result<Self, ProviderError> {
        let connect = |(name, server): (String, ToolServer)| async move {
            let client = Client::connect(&server, cwd, environment).await;
            client
                .map(|client| (name.clone(), client))
                .map_err(|error| {
                    ProviderError(format!(
                        "OpenCode MCP server {name} failed to connect: {error}"
                    ))
                })
        };
        let connected = futures_util::future::join_all(servers.into_iter().map(connect)).await;
        let mut tools = Self::default();
        let mut failure = None;
        for client in connected {
            match client {
                Ok((name, client)) if name == OWN => tools.own = Some(client),
                Ok(client) => tools.servers.push(client),
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        for (place, (server, client)) in tools.servers.iter().enumerate() {
            for tool in &client.tools {
                let name = server_tool(server, &tool.name);
                let own = (place, tool.name.clone());
                if tools.names.insert(name.clone(), own).is_some() {
                    failure.get_or_insert(ProviderError(format!(
                        "OpenCode MCP tool name {name} is provided by more than one server"
                    )));
                }
            }
        }
        match failure {
            Some(failure) => {
                tools.close().await;
                Err(failure)
            }
            None => Ok(tools),
        }
    }

    pub async fn close(&self) {
        let servers = self.servers.iter().map(|(_, client)| client);
        let all = self.own.iter().chain(servers).map(Client::close);
        futures_util::future::join_all(all).await;
    }

    /// Whether the plugin has to run tools of the agent's own servers.
    pub fn has_servers(&self) -> bool {
        !self.names.is_empty()
    }

    /// The server and the tool behind OpenCode's name.
    pub fn identify(&self, name: &str) -> Option<McpTool> {
        let (place, tool) = self.names.get(name)?;
        let (server, _) = self.servers.get(*place)?;
        Some(McpTool {
            server: server.clone(),
            tool: tool.clone(),
        })
    }

    fn own(&self) -> &[Tool] {
        self.own.as_ref().map_or(&[], |client| &client.tools)
    }

    fn of_servers(&self) -> Vec<Value> {
        let all = self.servers.iter().flat_map(|(server, client)| {
            client.tools.iter().map(move |tool| {
                json!({
                    "name": server_tool(server, &tool.name),
                    "description": tool.description.as_deref().unwrap_or_default(),
                    "inputSchema": tool.input,
                })
            })
        });
        all.collect()
    }

    /// What the servers want the model to know, in the form of OpenCode's own servers.
    fn instructions(&self) -> Option<String> {
        let mut lines = vec![];
        for (name, client) in &self.servers {
            let text = client.instructions.as_deref().map(str::trim);
            let Some(text) = text.filter(|text| !text.is_empty()) else {
                continue;
            };
            lines.push(format!("  <server name=\"{name}\">"));
            lines.extend(text.split('\n').map(|line| format!("    {line}")));
            lines.push("  </server>".into());
        }
        let lines = Some(lines).filter(|lines| !lines.is_empty())?;
        let lines = lines.join("\n");
        Some(format!("<mcp_instructions>\n{lines}\n</mcp_instructions>"))
    }
}

/// A conversation as the plugin sees it.
pub struct Scope {
    pub tools: Arc<Tools>,
    pub api: Api,
    /// For the commands of the agent and of its helpers.
    pub environment: Map<String, Value>,
}

type Scopes = Arc<Mutex<HashMap<String, Arc<Scope>>>>;

/// The daemon's side of the plugin. It ends with the last conversation that needs it.
pub struct Bridge {
    port: u16,
    token: String,
    scopes: Scopes,
    serving: AbortHandle,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

/// Keeps a conversation known to the plugin.
pub struct Bound {
    bridge: Arc<Bridge>,
    session: String,
}

impl Drop for Bound {
    fn drop(&mut self) {
        lock(&self.bridge.scopes).remove(&self.session);
    }
}

#[derive(Clone)]
struct Serving {
    token: String,
    scopes: Scopes,
}

impl Bridge {
    /// The user can name a port, for a tunnel to another machine. All providers share it then.
    pub async fn start(port: Option<u16>) -> Result<Arc<Self>, ProviderError> {
        static NAMED: tokio::sync::Mutex<Vec<Weak<Bridge>>> = tokio::sync::Mutex::const_new(vec![]);
        let Some(port) = port else {
            return Ok(Arc::new(Self::listen(0).await?));
        };
        let mut named = NAMED.lock().await;
        let running = named.iter().filter_map(Weak::upgrade);
        if let Some(bridge) = running.into_iter().find(|bridge| bridge.port == port) {
            return Ok(bridge);
        }
        let bridge = Arc::new(Self::listen(port).await?);
        named.retain(|bridge| bridge.strong_count() > 0);
        named.push(Arc::downgrade(&bridge));
        Ok(bridge)
    }

    async fn listen(port: u16) -> Result<Self, ProviderError> {
        let broken = |error: std::io::Error| {
            ProviderError(format!("The OpenCode bridge cannot start: {error}"))
        };
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await;
        let listener = listener.map_err(broken)?;
        let port = listener.local_addr().map_err(broken)?.port();
        let secret = rand::random::<[u8; 32]>();
        let token: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        let scopes = Scopes::default();
        let serving = Serving {
            token: token.clone(),
            scopes: Arc::clone(&scopes),
        };
        let router = Router::new()
            .route("/tools", get(list))
            .route("/sessions/{session}/context", get(context))
            .route("/sessions/{session}/tools/{tool}", post(run_own))
            .route("/sessions/{session}/mcp-tools/{tool}", post(run_of_server))
            .route("/sessions/{session}/descendants/{child}", post(adopt));
        let router = Router::new()
            .nest("/_internal/opencode", router)
            .fallback(|| async { refuse(StatusCode::NOT_FOUND, "Not found") })
            .layer(DefaultBodyLimit::max(LARGEST))
            .layer(axum::middleware::from_fn_with_state(
                serving.clone(),
                let_in,
            ))
            .with_state(serving);
        let running = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                tracing::error!(%error, "the OpenCode bridge ended");
            }
        });
        Ok(Self {
            port,
            token,
            scopes,
            serving: running.abort_handle(),
        })
    }

    /// Lets the plugin know a conversation until the result is dropped.
    pub fn bind(self: &Arc<Self>, session: &str, scope: Scope) -> Result<Bound, ProviderError> {
        let mut scopes = lock(&self.scopes);
        if scopes.contains_key(session) {
            return Err(ProviderError(format!(
                "OpenCode session {session} is already bound to a Paseo agent"
            )));
        }
        scopes.insert(session.into(), Arc::new(scope));
        Ok(Bound {
            bridge: Arc::clone(self),
            session: session.into(),
        })
    }

    /// What the plugin needs to reach us. `advertised` is our address as OpenCode sees it.
    pub fn connection(&self, session: &str, advertised: Option<&str>) -> Value {
        let address = format!("http://127.0.0.1:{}", self.port);
        let address = advertised.unwrap_or(&address);
        json!({ "sessionID": session, "baseUrl": address, "token": self.token })
    }
}

fn answer(status: StatusCode, body: &Value) -> Response {
    let kind = [(header::CONTENT_TYPE, "application/json")];
    (status, kind, body.to_string()).into_response()
}

fn refuse(status: StatusCode, why: &str) -> Response {
    answer(status, &json!({ "error": why }))
}

async fn let_in(
    State(serving): State<Serving>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let headers: &HeaderMap = request.headers();
    let given = headers.get(header::AUTHORIZATION);
    let given = given.and_then(|given| given.to_str().ok());
    if given != Some(&format!("Bearer {}", serving.token)) {
        return refuse(StatusCode::UNAUTHORIZED, "Unauthorized");
    }
    next.run(request).await
}

impl Serving {
    fn scope(&self, session: &str) -> Result<Arc<Scope>, Response> {
        let scopes = self.scopes.lock().unwrap_or_else(PoisonError::into_inner);
        scopes.get(session).cloned().ok_or_else(|| {
            let why = "OpenCode session is not bound to a Paseo agent";
            refuse(StatusCode::NOT_FOUND, why)
        })
    }
}

async fn list(
    State(serving): State<Serving>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, Response> {
    let Some(session) = query.get("sessionID") else {
        // Only the plugin of OpenCode 1 asks without a conversation.
        return Ok(answer(
            StatusCode::OK,
            &json!({ "tools": [], "mcpTools": [] }),
        ));
    };
    let scope = serving.scope(session)?;
    let own = scope.tools.own().iter().map(|tool| {
        // The plugin compares these letter by letter with those of other daemons.
        let mut all = json!({
            "name": tool.name,
            "description": tool.description,
            "inputSchema": tool.input,
        });
        if let Some(title) = tool.title.as_ref().filter(|title| !title.is_empty()) {
            all["title"] = title.as_str().into();
        }
        all
    });
    let own: Vec<_> = own.collect();
    let all = json!({ "tools": own, "mcpTools": scope.tools.of_servers() });
    Ok(answer(StatusCode::OK, &all))
}

async fn context(
    State(serving): State<Serving>,
    Path(session): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, Response> {
    let scope = serving.scope(&session)?;
    // OpenCode 2 gets the agent's variables in another way.
    let mut about = json!({ "env": {} });
    if query.contains_key("tools") {
        let own = scope.tools.own().iter().map(|tool| tool.name.as_str());
        about["tools"] = own.collect();
        about["mcpTools"] = scope.tools.of_servers().into();
        if let Some(instructions) = scope.tools.instructions() {
            about["mcpInstructions"] = instructions.into();
        }
    }
    Ok(answer(StatusCode::OK, &about))
}

async fn run_own(
    State(serving): State<Serving>,
    Path((session, tool)): Path<(String, String)>,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Response> {
    let scope = serving.scope(&session)?;
    let Some(client) = &scope.tools.own else {
        let why = "Paseo tools are disabled for this session";
        return Err(refuse(StatusCode::FORBIDDEN, why));
    };
    if !client.tools.iter().any(|known| known.name == tool) {
        let why = format!("Paseo tool not found: {tool}");
        return Err(refuse(StatusCode::NOT_FOUND, &why));
    }
    let arguments = read(body)?;
    // Some of these wait for other agents.
    let result = client.call(&tool, &arguments, None).await;
    // A tool that broke off is an error for OpenCode, but one that answers with an error is not.
    if let Ok(result) = &result
        && result["isError"] == true
        && result.get("structuredContent").is_none()
    {
        let why = result["content"][0]["text"].as_str().unwrap_or_default();
        return Err(refuse(StatusCode::BAD_REQUEST, why));
    }
    finish(result)
}

async fn run_of_server(
    State(serving): State<Serving>,
    Path((session, tool)): Path<(String, String)>,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Response> {
    let scope = serving.scope(&session)?;
    let found = scope.tools.names.get(&tool);
    let found = found.and_then(|(place, name)| Some((scope.tools.servers.get(*place)?, name)));
    let Some(((_, client), name)) = found else {
        let why = format!("MCP tool not found: {tool}");
        return Err(refuse(StatusCode::NOT_FOUND, &why));
    };
    let mut arguments = read(body)?;
    if !arguments.is_object() {
        arguments = json!({});
    }
    finish(client.call(name, &arguments, Some(CALL_LIMIT)).await)
}

/// Gives the agent's variables to a helper, before its first request.
async fn adopt(
    State(serving): State<Serving>,
    Path((session, child)): Path<(String, String)>,
) -> Result<Response, Response> {
    let scope = serving.scope(&session)?;
    let path = format!("/api/session/{child}/environment");
    let variables = json!({ "variables": scope.environment });
    let told = scope.api.tell(Method::PUT, &path, &variables).await;
    told.map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string()))?;
    Ok(answer(StatusCode::OK, &json!({})))
}

fn read(body: Result<Bytes, BytesRejection>) -> Result<Value, Response> {
    let body = body.map_err(|error| match error.status() {
        StatusCode::PAYLOAD_TOO_LARGE => {
            let why = "OpenCode bridge request body is too large";
            refuse(StatusCode::PAYLOAD_TOO_LARGE, why)
        }
        status => refuse(status, &error.body_text()),
    })?;
    if body.is_empty() {
        return Ok(json!({}));
    }
    let wrong = |_| refuse(StatusCode::BAD_REQUEST, "Malformed JSON request body");
    serde_json::from_slice(&body).map_err(wrong)
}

fn finish(result: Result<Value, Problem>) -> Result<Response, Response> {
    let mut result =
        result.map_err(|error| refuse(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string()))?;
    let is_silent = result["content"].as_array().is_none_or(Vec::is_empty);
    if is_silent && let Some(found) = result.get("structuredContent") {
        result["content"] = json!([{ "type": "text", "text": in_words(found) }]);
    } else if is_silent {
        result["content"] = json!([]);
    }
    Ok(answer(StatusCode::OK, &result))
}

/// A result without a text, for the model.
fn in_words(found: &Value) -> String {
    let mut text = String::new();
    for (name, value) in found.as_object().into_iter().flatten() {
        if let Some(all) = value.as_array() {
            text += &format!("{name}_count={}\n", all.len());
        }
    }
    if !text.is_empty() {
        text.push('\n');
    }
    text + &found.to_string()
}

#[cfg(test)]
mod tests {
    use axum::Json;
    use paseo_core::agents::RemoteServer;
    use url::Url;

    use super::super::http::collect;
    use super::*;

    /// A tool server whose tools say what they were given.
    async fn server(tool: &'static str) -> ToolServer {
        let answer = move |Json(asked): Json<Value>| async move {
            let given = &asked["params"]["arguments"];
            let result = match asked["method"].as_str().unwrap() {
                "initialize" => {
                    json!({ "protocolVersion": "2025-06-18", "instructions": "Hi\nyou" })
                }
                "tools/list" => {
                    let input = json!({ "type": "object" });
                    json!({ "tools": [{ "name": tool, "title": "", "inputSchema": input }] })
                }
                _ if given["fail"] == true => {
                    json!({ "isError": true, "content": [{ "type": "text", "text": "It failed" }] })
                }
                _ => json!({ "content": [], "structuredContent": { "given": [given] } }),
            };
            let id = &asked["id"];
            let answer = json!({ "jsonrpc": "2.0", "id": id, "result": result });
            match id.is_null() {
                true => StatusCode::ACCEPTED.into_response(),
                false => super::answer(StatusCode::OK, &answer),
            }
        };
        let router = Router::new().route("/", post(answer));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, router).await });
        ToolServer::Http(RemoteServer {
            url: format!("http://127.0.0.1:{port}/"),
            headers: None,
            always_load: None,
        })
    }

    async fn tools(servers: &[(&str, &'static str)]) -> Result<Tools, ProviderError> {
        let mut all = ToolServers::default();
        for (name, tool) in servers {
            all.insert((*name).into(), server(tool).await);
        }
        Tools::connect(all, "/", &Map::new()).await
    }

    /// Asks as the plugin does.
    async fn ask(bridge: &Bridge, path: &str, body: Option<&Value>) -> (u16, Value) {
        let known = bridge.connection("s", None);
        let mut api = Api::at(&Url::parse(known["baseUrl"].as_str().unwrap()).unwrap()).unwrap();
        let token = format!("Bearer {}", known["token"].as_str().unwrap());
        api.add_header("authorization", &token).unwrap();
        let path = format!("/_internal/opencode{path}");
        let method = if body.is_some() {
            Method::POST
        } else {
            Method::GET
        };
        let (response, _connection) = api.send(method, &path, &[], body, None).await.unwrap();
        let status = response.status().as_u16();
        let body = collect(response.into_body()).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn the_plugin_sees_and_runs_the_tools_of_its_conversation() {
        let tools = tools(&[("paseo", "own"), ("my server", "look.up")])
            .await
            .unwrap();
        let identity = tools.identify("my_server_look_up").unwrap();
        assert_eq!(
            (&*identity.server, &*identity.tool),
            ("my server", "look.up")
        );
        assert!(tools.has_servers() && tools.identify("own").is_none());

        let bridge = Bridge::start(None).await.unwrap();
        let scope = || Scope {
            tools: Arc::default(),
            api: Api::new(1, ""),
            environment: Map::new(),
        };
        let bound = bridge.bind(
            "s",
            Scope {
                tools: Arc::new(tools),
                ..scope()
            },
        );
        let bound = bound.unwrap();
        assert!(bridge.bind("s", scope()).is_err());

        let schema = json!({ "type": "object" });
        let own = json!({ "name": "own", "description": null, "inputSchema": schema });
        let other =
            json!({ "name": "my_server_look_up", "description": "", "inputSchema": schema });
        let listed = ask(&bridge, "/tools?sessionID=s", None).await;
        assert_eq!(
            listed,
            (200, json!({ "tools": [own], "mcpTools": [other] }))
        );
        let (_, context) = ask(&bridge, "/sessions/s/context?tools", None).await;
        assert_eq!(context["tools"], json!(["own"]));
        let instructions = "<mcp_instructions>\n  <server name=\"my server\">\n    Hi\n    you\n  \
                            </server>\n</mcp_instructions>";
        assert_eq!(context["mcpInstructions"], instructions);

        for path in [
            "/sessions/s/tools/own",
            "/sessions/s/mcp-tools/my_server_look_up",
        ] {
            let (status, answer) = ask(&bridge, path, Some(&json!({ "a": 1 }))).await;
            assert_eq!(status, 200);
            let text = "given_count=1\n\n{\"given\":[{\"a\":1}]}";
            assert_eq!(answer["content"][0]["text"], text);
        }
        let fail = json!({ "fail": true });
        let failed = ask(&bridge, "/sessions/s/tools/own", Some(&fail)).await;
        assert_eq!(failed, (400, json!({ "error": "It failed" })));
        let path = "/sessions/s/mcp-tools/my_server_look_up";
        assert_eq!(ask(&bridge, path, Some(&fail)).await.1["isError"], true);

        let long = json!({ "text": "a".repeat(LARGEST) });
        assert_eq!(ask(&bridge, path, Some(&long)).await.0, 413);
        for path in [
            "/sessions/s/tools/no",
            "/sessions/s/mcp-tools/no",
            "/sessions/t/tools/own",
            "/x",
        ] {
            assert_eq!(ask(&bridge, path, Some(&json!({}))).await.0, 404, "{path}");
        }
        drop(bound);
        assert_eq!(ask(&bridge, "/sessions/s/context", None).await.0, 404);
    }

    #[tokio::test]
    async fn nobody_else_is_let_in() {
        let bridge = Bridge::start(None).await.unwrap();
        let api = Api::new(bridge.port, "guess");
        let sent = api.send(Method::GET, "/_internal/opencode/tools", &[], None, None);
        assert_eq!(sent.await.unwrap().0.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_name_belongs_to_one_server_and_every_server_has_to_answer() {
        let twice = tools(&[("a b", "x"), ("a_b", "x")]).await.err().unwrap();
        assert!(
            twice
                .0
                .contains("a_b_x is provided by more than one server")
        );
        let mut servers = ToolServers::default();
        servers.insert(
            "gone".into(),
            ToolServer::Http(RemoteServer {
                url: "http://127.0.0.1:1".into(),
                headers: None,
                always_load: None,
            }),
        );
        let error = Tools::connect(servers, "/", &Map::new())
            .await
            .err()
            .unwrap();
        assert!(
            error
                .0
                .starts_with("OpenCode MCP server gone failed to connect: ")
        );
    }

    #[tokio::test]
    async fn a_named_port_is_shared() {
        // Another test can take a free port before the bridge does.
        let mut started = None;
        for _ in 0..20 {
            let free = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = free.local_addr().unwrap().port();
            drop(free);
            if let Ok(one) = Bridge::start(Some(port)).await {
                started = Some((port, one));
                break;
            }
        }
        let (port, one) = started.unwrap();
        let two = Bridge::start(Some(port)).await.unwrap();
        assert!(Arc::ptr_eq(&one, &two));
    }

    #[test]
    fn an_empty_body_is_an_empty_input() {
        assert_eq!(read(Ok(Bytes::new())).unwrap(), json!({}));
        assert!(read(Ok(Bytes::from("{"))).is_err());
    }
}
