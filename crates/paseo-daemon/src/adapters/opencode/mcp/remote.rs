//! A tool server behind a web address. Every message is a request of its own.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::future::BoxFuture;
use hyper::header::{ACCEPT, HeaderMap, HeaderValue};
use hyper::{Method, StatusCode};
use paseo_core::agents::RemoteServer;
use serde_json::Value;
use tokio::time::timeout;
use url::{Position, Url};

use super::super::super::child::lock;
use super::super::http::{Api, Events, Failure, collect, is_kind};
use super::{Heard, Problem, Way, canceled, hear, notice, request};
use crate::providers::ProviderError;

const SESSION: &str = "mcp-session-id";
const VERSION: &str = "mcp-protocol-version";
const END_LIMIT: Duration = Duration::from_secs(2);

/// Where a server is: its address, and the path with the query.
pub fn address(server: &RemoteServer) -> Result<(Api, Url), Problem> {
    let broken = |error: ProviderError| Problem::Broken(error.0);
    let url = Url::parse(&server.url).map_err(|error| Problem::Broken(error.to_string()))?;
    let mut top = url.clone();
    top.set_path("");
    let mut api = Api::at(&top).map_err(broken)?;
    for (name, value) in server.headers.iter().flatten() {
        api.add_header(name, value).map_err(broken)?;
    }
    Ok((api, url))
}

/// The path of an address, with its query.
pub fn path(url: &Url) -> &str {
    &url[Position::BeforePath..Position::AfterQuery]
}

pub struct Remote {
    api: Api,
    path: String,
    last: AtomicU64,
    /// What the server wants to see again with every message.
    known: Mutex<HeaderMap>,
}

impl Remote {
    pub fn new(server: &RemoteServer) -> Result<Self, Problem> {
        let (api, url) = address(server)?;
        Ok(Self {
            api,
            path: path(&url).into(),
            last: AtomicU64::new(0),
            known: Mutex::default(),
        })
    }

    async fn send(&self, message: &Value, wanted: Option<u64>) -> Result<Value, Problem> {
        let broken = |failure: Failure| Problem::Broken(failure.to_string());
        let mut headers = lock(&self.known).clone();
        let has_session = headers.contains_key(SESSION);
        let kinds = HeaderValue::from_static("application/json, text/event-stream");
        headers.insert(ACCEPT, kinds);
        let sent = self
            .api
            .send(Method::POST, &self.path, &[], Some(message), Some(headers));
        let (response, connection) = sent.await.map_err(broken)?;
        if let Some(session) = response.headers().get(SESSION) {
            lock(&self.known).insert(SESSION, session.clone());
        }
        let status = response.status();
        if status == StatusCode::NOT_FOUND && has_session {
            return Err(Problem::Forgotten);
        }
        let is_stream = is_kind(&response, "text/event-stream");
        if !status.is_success() || !is_stream {
            let text = collect(response.into_body()).await;
            let text = text.map_err(|error| Problem::Broken(error.to_string()))?;
            if !status.is_success() {
                let text = String::from_utf8_lossy(&text);
                return Err(Problem::Broken(format!(
                    "Error POSTing to endpoint (HTTP {}): {text}",
                    status.as_u16()
                )));
            }
            let Some(wanted) = wanted else {
                return Ok(Value::Null);
            };
            let answer = serde_json::from_slice(&text);
            let answer = answer.map_err(|error| Problem::Broken(error.to_string()))?;
            return self.find(answer, wanted).await.unwrap_or_else(|| {
                let why = "the MCP server did not answer the request";
                Err(Problem::Broken(why.into()))
            });
        }
        let Some(wanted) = wanted else {
            return Ok(Value::Null);
        };
        let mut events = Events::of(&self.path, response, connection);
        loop {
            let text = events.next_text().await.map_err(broken)?;
            if let Ok(message) = serde_json::from_str(&text)
                && let Some(answer) = self.find(message, wanted).await
            {
                return answer;
            }
        }
    }

    /// The answer to our request, if this is it.
    async fn find(&self, message: Value, wanted: u64) -> Option<Result<Value, Problem>> {
        match hear(message) {
            Heard::Answer(id, answer) if id == wanted => {
                Some(answer.map_err(|(code, message)| Problem::Refused { code, message }))
            }
            Heard::Asked(answer) => {
                let headers = lock(&self.known).clone();
                let sent =
                    self.api
                        .send(Method::POST, &self.path, &[], Some(&answer), Some(headers));
                if let Err(error) = sent.await {
                    tracing::debug!(%error, "a tool server did not take an answer");
                }
                None
            }
            _ => None,
        }
    }
}

/// Tells the server if nobody waits for the answer any more.
struct Asked<'a> {
    remote: &'a Remote,
    id: u64,
    over: bool,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        if self.over {
            return;
        }
        let (api, path) = (self.remote.api.clone(), self.remote.path.clone());
        let (headers, message) = (lock(&self.remote.known).clone(), canceled(self.id));
        tokio::spawn(async move {
            let sent = api.send(Method::POST, &path, &[], Some(&message), Some(headers));
            // The server may be gone, and then nothing goes on there.
            drop(timeout(END_LIMIT, sent).await);
        });
    }
}

impl Way for Remote {
    fn ask<'a>(&'a self, method: &'a str, params: Value) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async move {
            let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
            let message = request(id, method, params);
            let mut asked = Asked {
                remote: self,
                id,
                over: false,
            };
            let answer = self.send(&message, Some(id)).await;
            asked.over = true;
            answer
        })
    }

    fn tell<'a>(&'a self, method: &'a str, params: Value) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move { self.send(&notice(method, params), None).await.map(drop) })
    }

    fn agree(&self, version: &str) {
        if let Ok(version) = HeaderValue::try_from(version) {
            lock(&self.known).insert(VERSION, version);
        }
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            let headers = lock(&self.known).clone();
            if !headers.contains_key(SESSION) {
                return;
            }
            let ended = self
                .api
                .send(Method::DELETE, &self.path, &[], None, Some(headers));
            if !matches!(timeout(END_LIMIT, ended).await, Ok(Ok(_))) {
                tracing::debug!("a tool server may keep a session that nobody needs");
            }
        })
    }
}
