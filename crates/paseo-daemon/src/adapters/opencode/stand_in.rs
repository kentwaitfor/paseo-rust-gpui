//! A stand-in for OpenCode's server, with one conversation. It says and asks what the real one did
//! in a recording, and the message decides what happens.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

use super::super::child::lock;
use super::super::program::Launch;
use crate::adapters::files::TestFolder;

pub struct StandIn {
    fake: Arc<Fake>,
    port: u16,
    folder: TestFolder,
    serving: JoinHandle<()>,
}

struct Fake {
    state: Mutex<Conversation>,
    events: broadcast::Sender<String>,
    /// Counts how often all connections broke.
    breaks: watch::Sender<u32>,
}

#[derive(Default)]
struct Conversation {
    /// The method and path of each request, with its body.
    asked: Vec<(String, Value)>,
    title: Value,
    /// The folder with the user's settings.
    settings: String,
    messages: Vec<Value>,
    works: bool,
    outcome: Option<&'static str>,
    idle: u64,
    permission: Option<String>,
    helpers: IndexMap<String, Helper>,
    /// The commands in the background.
    shells: Vec<Value>,
    /// A message waits for the next turn of this conversation.
    waits: Option<String>,
    /// Counts the events about turns, and the names.
    sequence: u64,
}

#[derive(Default)]
struct Helper {
    parent: String,
    works: bool,
    updated: u64,
    messages: Vec<Value>,
    asks: bool,
}

impl Helper {
    fn session(&self, id: &str) -> Value {
        json!({
            "id": id, "parentID": self.parent, "agent": "explore", "title": "Look around",
            "tokens": { "input": 5, "output": 0, "reasoning": 0,
                        "cache": { "read": 0, "write": 0 } },
            "outcome": (!self.works).then_some("succeeded"),
            "location": { "directory": "/top/work" }, "time": { "updated": self.updated },
        })
    }
}

impl StandIn {
    /// The agent, or one of its helpers, starts a helper.
    pub fn start_helper(&self, id: &str, parent: &str) {
        let helper = Helper {
            parent: parent.into(),
            works: true,
            updated: 1000,
            ..Helper::default()
        };
        lock(&self.fake.state).helpers.insert(id.into(), helper);
        let about = json!({ "parentID": parent });
        self.fake.tell_of(id, "session.created", about);
    }

    /// The helper begins an answer, with an event for the beginning and one for each word.
    pub fn helper_says(&self, id: &str, words: &[&str]) {
        let place = json!({ "assistantMessageID": format!("msg_{id}"), "ordinal": 0 });
        if let Some(helper) = lock(&self.fake.state).helpers.get_mut(id) {
            helper.messages = vec![json!({
                "id": format!("msg_{id}"), "type": "assistant", "time": { "created": 2000 },
                "content": [{ "type": "text", "text": "" }],
            })];
        }
        self.fake.tell_of(id, "session.text.started", place.clone());
        for word in words {
            let mut delta = place.clone();
            delta["delta"] = (*word).into();
            self.fake.tell_of(id, "session.text.delta", delta);
        }
    }

    pub fn helper_asks(&self, id: &str) {
        lock(&self.fake.state).helpers[id].asks = true;
        let about = json!({ "id": "per_helper" });
        self.fake.tell_of(id, "permission.asked", about);
    }

    pub fn finish_helper(&self, id: &str, text: &str) {
        {
            let mut state = lock(&self.fake.state);
            let helper = &mut state.helpers[id];
            helper.works = false;
            helper.updated = 3000;
            helper.messages[0]["content"][0]["text"] = text.into();
            helper.messages[0]["time"]["completed"] = 3000.into();
        }
        self.fake
            .tell_of(id, "session.execution.succeeded", json!({}));
    }

    /// A message waits for the next turn of this conversation.
    pub fn leave_waiting(&self, id: Option<&str>) {
        lock(&self.fake.state).waits = id.map(str::to_owned);
    }

    pub fn delete_helper(&self, id: &str) {
        lock(&self.fake.state).helpers.shift_remove(id);
        self.fake.tell_of(id, "session.deleted", json!({}));
    }

    /// The agent leaves a command running.
    pub fn leave_running(&self, id: &str) {
        let tool = json!({
            "type": "tool", "id": "call", "name": "shell", "state": {
                "status": "completed", "input": { "description": "Serve" },
                "metadata": { "status": "running", "shellID": id },
            }
        });
        {
            let mut state = lock(&self.fake.state);
            state.messages.push(json!({
                "id": "msg_shell", "type": "assistant", "content": [tool],
                "time": { "created": 1, "completed": 2 },
            }));
            state.shells.push(json!({
                "id": id, "status": "running", "command": "serve",
                "metadata": { "sessionID": "ses_1" },
            }));
        }
        self.fake.tell("session.tool.success", json!({}));
    }

    pub async fn start() -> Self {
        let fake = Arc::new(Fake {
            state: Mutex::default(),
            events: broadcast::Sender::new(256),
            breaks: watch::Sender::new(0),
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = Router::new().fallback(serve).with_state(Arc::clone(&fake));
        let serving = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let folder = TestFolder::new();
        Self {
            fake,
            port,
            folder,
            serving,
        }
    }

    /// A program that says that it is the server, until its file is taken away.
    pub fn launch(&self) -> Launch {
        let file = self.folder.0.join("runs");
        std::fs::write(&file, "").unwrap();
        let script = format!(
            "[ \"$0\" = --version ] && echo 2.6.7 && exit
             echo opencode server listening on http://127.0.0.1:{}
             while [ -e '{}' ]; do sleep 0.05; done
             exit 7",
            self.port,
            file.display()
        );
        let program = vec!["/bin/sh".into(), "-c".into(), script];
        Launch::new("opencode", Some(program), Default::default())
    }

    /// Lets others find the server as one that runs already, and returns the settings for that.
    pub fn as_service(&self) -> Launch {
        let settings = self.folder.0.join("settings");
        let note = json!({
            "url": format!("http://127.0.0.1:{}", self.port),
            "password": "word",
            "pid": 7,
            "version": "2.6.7",
        });
        std::fs::create_dir(self.folder.0.join("opencode")).unwrap();
        let file = self.folder.0.join("opencode/service.json");
        std::fs::write(file, note.to_string()).unwrap();
        lock(&self.fake.state).settings = settings.to_str().unwrap().into();
        let around = [
            ("XDG_STATE_HOME", self.folder.0.to_str().unwrap().to_owned()),
            ("OPENCODE_CONFIG_DIR", settings.to_str().unwrap().to_owned()),
        ];
        let around = around.map(|(name, value)| (name.to_owned(), value));
        Launch::new("opencode", Some(vec!["/top/none".into()]), around.into())
    }

    pub fn settings(&self) -> std::path::PathBuf {
        self.folder.0.join("settings")
    }

    /// Nobody listens any more.
    pub async fn stop(&mut self) {
        self.serving.abort();
        assert!((&mut self.serving).await.is_err());
        self.break_connections();
    }

    pub fn end_program(&self) {
        std::fs::remove_file(self.folder.0.join("runs")).unwrap();
    }

    /// The bodies of all requests with this method and path.
    pub fn asked_for(&self, what: &str) -> Vec<Value> {
        let state = lock(&self.fake.state);
        let asked = state.asked.iter().filter(|(asked, _)| asked == what);
        asked.map(|(_, body)| body.clone()).collect()
    }

    pub fn break_connections(&self) {
        self.fake.breaks.send_modify(|count| *count += 1);
    }

    /// The rest of a long answer.
    pub fn finish_answer(&self) {
        self.fake.answer(&["two ", "three"]);
        self.fake.end("succeeded", json!({}));
    }

    pub fn answer_permission(&self, decision: &str) {
        self.fake.decide(decision);
    }

    pub fn work_alone(&self) {
        self.fake.begin();
        self.fake.answer(&["Done"]);
        self.fake.end("succeeded", json!({}));
    }
}

fn now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    u64::try_from(since.unwrap().as_millis()).unwrap()
}

impl Fake {
    fn tell(&self, kind: &str, data: Value) {
        self.tell_of("ses_1", kind, data);
    }

    fn tell_of(&self, session: &str, kind: &str, mut data: Value) {
        data["sessionID"] = session.into();
        let mut event = json!({ "id": "evt", "type": kind, "created": now(), "data": data });
        if kind.starts_with("session.execution.") {
            let mut state = lock(&self.state);
            state.sequence += 1;
            event["durable"] = json!({ "seq": state.sequence });
        }
        // It fails if nobody listens.
        let _ = self.events.send(format!("data: {event}\n\n"));
    }

    fn begin(&self) {
        lock(&self.state).works = true;
        self.tell("session.execution.started", json!({}));
    }

    /// Adds words to the last answer, or begins one.
    fn answer(&self, words: &[&str]) {
        let (id, new) = {
            let mut state = lock(&self.state);
            let last = state.messages.last_mut();
            let last = last.filter(|message| message["type"] == "assistant");
            let new = last.is_none();
            if new {
                let id = format!("msg_answer_{}", state.messages.len());
                let content = json!([{ "type": "text", "text": "" }]);
                let time = json!({ "created": now() });
                state.messages.push(
                    json!({ "id": id, "type": "assistant", "content": content, "time": time }),
                );
            }
            let answer = state.messages.last_mut().unwrap();
            let text = answer["content"][0]["text"].as_str().unwrap();
            let text = format!("{text}{}", words.concat());
            answer["content"][0]["text"] = text.into();
            (answer["id"].clone(), new)
        };
        let place = json!({ "assistantMessageID": id, "ordinal": 0 });
        if new {
            self.tell("session.text.started", place.clone());
        }
        for word in words {
            let mut delta = place.clone();
            delta["delta"] = (*word).into();
            self.tell("session.text.delta", delta);
        }
    }

    fn end(&self, how: &'static str, about: Value) {
        {
            let mut state = lock(&self.state);
            state.works = false;
            state.outcome = Some(how);
            // Two turns can end in the same millisecond here.
            state.idle = now().max(state.idle + 1);
            let time = json!({ "created": now(), "completed": now() });
            let last = state.messages.last_mut();
            if let Some(answer) = last.filter(|message| message["type"] == "assistant") {
                answer["time"] = time;
            }
            let id = format!("msg_end_{}", state.messages.len());
            state.messages.push(json!({
                "id": id, "type": "idle", "outcome": how, "error": about.get("error"),
                "time": { "created": now() },
            }));
        }
        self.tell(&format!("session.execution.{how}"), about);
    }

    fn work(&self, text: &str) {
        self.begin();
        match text {
            "SLOW" => {}
            "LONG" => self.answer(&["One "]),
            "BROKEN" => {
                let error = json!({ "type": "provider", "message": "No more", "status": 429 });
                self.end("failed", json!({ "error": error }));
            }
            "RUN" => {
                let id = {
                    let mut state = lock(&self.state);
                    let id = format!("per_{}", state.messages.len());
                    state.permission = Some(id.clone());
                    id
                };
                self.tell("permission.asked", json!({ "id": id }));
            }
            _ => {
                self.answer(&["HEARD: ", text]);
                self.end("succeeded", json!({}));
            }
        }
    }

    /// `false` if nothing waits for a decision.
    fn decide(&self, decision: &str) -> bool {
        let Some(id) = lock(&self.state).permission.take() else {
            return false;
        };
        let reply = json!({ "requestID": id, "reply": decision });
        self.tell("permission.replied", reply);
        match decision {
            "reject" => self.end("interrupted", json!({ "reason": "shutdown" })),
            _ => self.end("succeeded", json!({})),
        }
        true
    }

    fn session(&self) -> Value {
        let state = lock(&self.state);
        let nothing = json!({ "input": 0, "output": 0, "reasoning": 0,
                              "cache": { "read": 0, "write": 0 } });
        json!({ "data": {
            "id": "ses_1", "agent": "build", "title": state.title, "cost": 0, "tokens": nothing,
            "outcome": state.outcome, "location": { "directory": "/top/work" },
            "time": { "created": 1, "updated": 1, "idle": state.idle },
        } })
    }

    fn messages(&self, newest_first: bool) -> Value {
        let mut messages = lock(&self.state).messages.clone();
        if newest_first {
            messages.reverse();
        }
        json!({ "data": messages, "cursor": {} })
    }

    fn requests(&self) -> Value {
        let state = lock(&self.state);
        let request = state.permission.iter().map(
            |id| json!({ "id": id, "sessionID": "ses_1", "action": "shell", "resources": ["ls"] }),
        );
        json!({ "data": request.collect::<Vec<_>>() })
    }

    /// What is asked about helpers. `None` if it is about something else.
    fn of_helper(&self, method: &str, uri: &Uri) -> Option<Response> {
        let mut state = lock(&self.state);
        let (path, query) = (uri.path(), uri.query().unwrap_or_default());
        let data = if (method, path) == ("GET", "/api/session") {
            let parent = query
                .split('&')
                .find_map(|part| part.strip_prefix("parentID="))?;
            let all = state.helpers.iter();
            let own = all.filter(|(_, helper)| helper.parent == parent);
            own.map(|(id, helper)| helper.session(id)).collect()
        } else {
            let rest = path.strip_prefix("/api/session/ses_helper")?;
            let (number, what) = rest.split_once('/').unwrap_or((rest, ""));
            let id = format!("ses_helper{number}");
            let Some(helper) = state.helpers.get_mut(&id) else {
                let gone = json!({ "_tag": "SessionNotFoundError" }).to_string();
                return Some((StatusCode::NOT_FOUND, gone).into_response());
            };
            match (method, what) {
                ("GET", "") => helper.session(&id),
                ("GET", "message") => helper.messages.iter().rev().cloned().collect(),
                ("GET", "permission") if helper.asks => {
                    json!([{ "id": "per_helper", "action": "shell", "resources": ["ls"] }])
                }
                ("GET", _) => json!([]),
                _ => {
                    helper.asks &= !what.ends_with("/reply");
                    return Some(StatusCode::NO_CONTENT.into_response());
                }
            }
        };
        Some(axum::Json(json!({ "data": data, "cursor": {} })).into_response())
    }

    fn listen(&self) -> Response {
        let hello = json!({ "type": "server.connected", "data": {} });
        let hello = Some(format!("data: {hello}\n\n"));
        let start = (hello, self.events.subscribe(), self.breaks.subscribe());
        let events = futures_util::stream::unfold(start, |(hello, mut events, mut breaks)| async {
            if let Some(hello) = hello {
                return Some((Ok::<_, std::io::Error>(hello), (None, events, breaks)));
            }
            tokio::select! {
                biased;
                _ = breaks.changed() => None,
                event = events.recv() => event.ok().map(|event| (Ok(event), (None, events, breaks))),
            }
        });
        let kind = [(header::CONTENT_TYPE, "text/event-stream")];
        (kind, Body::from_stream(events)).into_response()
    }
}

async fn serve(State(fake): State<Arc<Fake>>, method: Method, uri: Uri, body: Bytes) -> Response {
    let path = uri.path();
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let asked = format!("{method} {path}");
    lock(&fake.state).asked.push((asked.clone(), body.clone()));
    if let Some(id) = path.strip_suffix("/inbox") {
        let waits = lock(&fake.state).waits.clone();
        let waits = waits.is_some_and(|waits| id.ends_with(&waits));
        let data = if waits { json!([{}]) } else { json!([]) };
        return axum::Json(json!({ "data": data })).into_response();
    }
    if let Some(answer) = fake.of_helper(method.as_str(), &uri) {
        return answer;
    }
    let own = path.strip_prefix("/api/session/ses_1").unwrap_or_default();
    let answer = match (method.as_str(), path, own) {
        ("GET", "/api/event", _) => return fake.listen(),
        ("GET", "/api/info", _) => json!({ "version": "2.6.7", "pid": 7 }),
        ("GET", "/api/config", _) => {
            let settings = &lock(&fake.state).settings;
            json!([{ "type": "document" }, { "type": "directory", "path": settings }])
        }
        ("GET", "/api/plugin", _) => {
            json!({ "data": [{ "id": "paseo", "state": { "status": "active" } }] })
        }
        ("GET", "/api/session/active", _) => {
            let state = lock(&fake.state);
            let helpers = state.helpers.iter().filter(|(_, helper)| helper.works);
            let own = state.works.then_some("ses_1");
            let all = helpers.map(|(id, _)| id.as_str()).chain(own);
            let all = all.map(|id| (id.to_owned(), json!({ "type": "running" })));
            json!({ "data": all.collect::<Map<_, _>>() })
        }
        ("GET", "/api/shell", _) => json!({ "data": lock(&fake.state).shells }),
        ("DELETE", path, _) if path.starts_with("/api/shell/") => {
            lock(&fake.state)
                .shells
                .retain(|shell| !path.ends_with(shell["id"].as_str().unwrap()));
            return StatusCode::NO_CONTENT.into_response();
        }
        ("POST", "/api/session", _) => {
            lock(&fake.state).title = body["title"].clone();
            fake.session()
        }
        ("GET", "/api/session/ses_1", _) => fake.session(),
        ("GET", _, "/message") => {
            let newest_first = uri.query().is_some_and(|query| query.contains("desc"));
            fake.messages(newest_first)
        }
        ("GET", _, "/permission") => fake.requests(),
        ("POST", _, "/prompt") => {
            let text = body["text"].as_str().unwrap_or_default();
            let id = {
                let mut state = lock(&fake.state);
                let users = state
                    .messages
                    .iter()
                    .filter(|m| m["type"] == "user")
                    .count();
                let id = format!("msg_{}", users + 1);
                let time = json!({ "created": now() });
                state
                    .messages
                    .push(json!({ "id": id, "type": "user", "time": time,
                                  "text": text, "metadata": body["metadata"] }));
                id
            };
            fake.work(text);
            json!({ "data": { "id": id } })
        }
        ("POST", _, "/interrupt") => {
            if lock(&fake.state).works {
                fake.end("interrupted", json!({ "reason": "user" }));
            }
            json!({ "interrupted": true })
        }
        ("POST", _, own) if own.starts_with("/permission/") => {
            if !fake.decide(body["decision"].as_str().unwrap_or_default()) {
                let gone = json!({ "_tag": "PermissionNotFoundError" }).to_string();
                return (StatusCode::NOT_FOUND, gone).into_response();
            }
            return StatusCode::NO_CONTENT.into_response();
        }
        ("POST", "/api/rpc/paseo.bridge/bind", _) => {
            json!({ "output": { "features": { "mcpTools": true } } })
        }
        ("POST", "/api/rpc/paseo.bridge/unbind" | "/api/rpc/paseo.bridge/refresh", _) => {
            json!({ "output": {} })
        }
        ("GET", ..) => json!({ "data": [] }),
        _ => return StatusCode::NO_CONTENT.into_response(),
    };
    let kind = [(header::CONTENT_TYPE, "application/json")];
    (kind, answer.to_string()).into_response()
}
