//! Talking to OpenCode's own web server, which only this machine can reach.

use std::convert::Infallible;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hyper::body::{Body, Bytes, Frame, Incoming, SizeHint};
use hyper::client::conn::http1;
use hyper::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HOST};
use hyper::rt::{Read, ReadBufCursor, Write};
use hyper::{Method, Request, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::task::AbortHandle;

use crate::providers::ProviderError;

/// How long an answer may take. Whoever cannot wait that long sets a limit of its own.
const ANSWER_LIMIT: Duration = Duration::from_secs(300);
/// The server sends something at least every few seconds.
const SILENCE_LIMIT: Duration = Duration::from_secs(45);
/// One event, as in OpenCode's own client.
const EVENT_LIMIT: usize = 16 * 1024 * 1024;

/// Why OpenCode's server gave no useful answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("OpenCode {path} failed (HTTP {status})")]
    Refused {
        path: String,
        status: u16,
        /// OpenCode's name for the reason.
        tag: Option<String>,
    },
    #[error(
        "OpenCode {path} returned HTML instead of JSON; incompatible OpenCode API (HTTP {status})"
    )]
    Page { path: String, status: u16 },
    #[error("OpenCode {path} failed: {why}")]
    Broken { path: String, why: String },
}

impl Failure {
    fn broken(path: &str, why: impl ToString) -> Self {
        Self::Broken {
            path: path.into(),
            why: why.to_string(),
        }
    }

    /// What was asked for does not exist, or not any more.
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Refused { status: 404, .. })
    }

    /// The server has not opened the folder yet.
    pub fn is_missing_folder(&self) -> bool {
        self.is_missing() && self.tag() == Some("LocationNotFoundError")
    }

    pub fn is_missing_session(&self) -> bool {
        self.is_missing() && self.tag() == Some("SessionNotFoundError")
    }

    fn tag(&self) -> Option<&str> {
        match self {
            Self::Refused { tag, .. } => tag.as_deref(),
            _ => None,
        }
    }
}

impl From<Failure> for ProviderError {
    fn from(failure: Failure) -> Self {
        Self(failure.to_string())
    }
}

/// Where the server is, and what it lets us in with.
#[derive(Clone)]
pub struct Api {
    port: u16,
    authorization: String,
}

impl Api {
    pub fn new(port: u16, password: &str) -> Self {
        let name = BASE64_STANDARD.encode(format!("opencode:{password}"));
        Self {
            port,
            authorization: format!("Basic {name}"),
        }
    }

    pub async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, Failure> {
        self.read(Method::GET, path, query, None).await
    }

    /// For an answer that says something.
    pub async fn post<T: DeserializeOwned>(&self, path: &str, body: &Value) -> Result<T, Failure> {
        self.read(Method::POST, path, &[], Some(body)).await
    }

    /// For an answer that only says that it is done.
    pub async fn tell(&self, method: Method, path: &str, body: &Value) -> Result<(), Failure> {
        self.ask(method, path, &[], Some(body)).await.map(drop)
    }

    pub async fn delete(&self, path: &str, query: &[(&str, &str)]) -> Result<(), Failure> {
        self.ask(Method::DELETE, path, query, None).await.map(drop)
    }

    async fn read<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<T, Failure> {
        let answer = self.ask(method, path, query, body).await?;
        serde_json::from_slice(&answer).map_err(|error| Failure::broken(path, error))
    }

    async fn ask(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Vec<u8>, Failure> {
        let answered = async {
            let (response, connection) = self.send(method, path, query, body).await?;
            let status = response.status();
            let page = is_kind(&response, "text/html");
            let answer = collect(response.into_body())
                .await
                .map_err(|error| Failure::broken(path, error))?;
            drop(connection);
            accept(path, status, page, answer)
        };
        let answered = tokio::time::timeout(ANSWER_LIMIT, answered).await;
        answered.unwrap_or_else(|_| Err(Failure::broken(path, "no answer in time")))
    }

    /// Everything that happens on the server from now on.
    pub async fn events(&self) -> Result<Events, Failure> {
        let path = "/api/event";
        let sent = tokio::time::timeout(SILENCE_LIMIT, self.send(Method::GET, path, &[], None));
        let sent = sent
            .await
            .map_err(|_| Failure::broken(path, "no answer in time"))?;
        let (response, connection) = sent?;
        let status = response.status();
        let page = is_kind(&response, "text/html");
        if !status.is_success() || page {
            let refused = accept(path, status, page, vec![]);
            return Err(refused.err().unwrap_or_else(|| odd_answer(path)));
        }
        if !is_kind(&response, "text/event-stream") {
            return Err(odd_answer(path));
        }
        Ok(Events {
            body: response.into_body(),
            blocks: Blocks::default(),
            _connection: connection,
        })
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<(Response<Incoming>, Connection), Failure> {
        let broken = |error: &dyn std::error::Error| Failure::broken(path, error);
        let mut target = path.to_owned();
        if !query.is_empty() {
            let mut letters = url::form_urlencoded::Serializer::new(String::new());
            letters.extend_pairs(query);
            target = format!("{path}?{}", letters.finish());
        }
        let mut request = Request::builder()
            .method(method)
            .uri(target)
            .header(HOST, format!("127.0.0.1:{}", self.port))
            .header(ACCEPT, "*/*")
            .header(AUTHORIZATION, &self.authorization);
        if body.is_some() {
            request = request.header(CONTENT_TYPE, "application/json");
        }
        let body = Letter(body.map(|body| Bytes::from(body.to_string())));
        let request = request.body(body).map_err(|error| broken(&error))?;

        let stream = TcpStream::connect(("127.0.0.1", self.port)).await;
        let stream = Stream(stream.map_err(|error| broken(&error))?);
        let (mut sender, connection) = http1::handshake(stream)
            .await
            .map_err(|error| broken(&error))?;
        let running = tokio::spawn(async move {
            if let Err(error) = connection.await {
                tracing::debug!(%error, "a connection to OpenCode broke");
            }
        });
        let connection = Connection(running.abort_handle());
        let response = sender.send_request(request).await;
        Ok((response.map_err(|error| broken(&error))?, connection))
    }
}

/// Makes sure that a connection ends with its use.
struct Connection(AbortHandle);

impl Drop for Connection {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn odd_answer(path: &str) -> Failure {
    Failure::broken(path, "unexpected kind of answer")
}

fn is_kind(response: &Response<Incoming>, kind: &str) -> bool {
    let named = response.headers().get(CONTENT_TYPE);
    let named = named.and_then(|named| named.to_str().ok());
    named.is_some_and(|named| named.contains(kind))
}

fn accept(path: &str, status: StatusCode, page: bool, answer: Vec<u8>) -> Result<Vec<u8>, Failure> {
    let path = path.to_owned();
    if page {
        let status = status.as_u16();
        return Err(Failure::Page { path, status });
    }
    if status.is_success() {
        return Ok(answer);
    }
    let reason: Option<Value> = serde_json::from_slice(&answer).ok();
    let tag = reason.and_then(|reason| reason["_tag"].as_str().map(str::to_owned));
    let status = status.as_u16();
    Err(Failure::Refused { path, status, tag })
}

async fn next_piece(body: &mut Incoming) -> Option<hyper::Result<Bytes>> {
    loop {
        let frame = std::future::poll_fn(|context| Pin::new(&mut *body).poll_frame(context));
        match frame.await? {
            // Something else than data is only about the transport.
            Ok(frame) => {
                if let Ok(piece) = frame.into_data() {
                    return Some(Ok(piece));
                }
            }
            Err(error) => return Some(Err(error)),
        }
    }
}

async fn collect(mut body: Incoming) -> hyper::Result<Vec<u8>> {
    let mut all = vec![];
    while let Some(piece) = next_piece(&mut body).await {
        all.extend_from_slice(&piece?);
    }
    Ok(all)
}

/// The server's events, until the connection breaks.
pub struct Events {
    body: Incoming,
    blocks: Blocks,
    _connection: Connection,
}

impl Events {
    /// The next event. Nothing is lost if this is dropped early.
    pub async fn next(&mut self) -> Result<Value, Failure> {
        let broken = |why: String| Failure::broken("/api/event", why);
        loop {
            if let Some(event) = self.blocks.next().map_err(broken)? {
                return Ok(event);
            }
            let piece = tokio::time::timeout(SILENCE_LIMIT, next_piece(&mut self.body)).await;
            match piece {
                Ok(Some(Ok(piece))) => self.blocks.add(&piece),
                Ok(Some(Err(error))) => return Err(broken(error.to_string())),
                Ok(None) => return Err(broken("the events ended".into())),
                Err(_) => return Err(broken("the server fell silent".into())),
            }
        }
    }
}

/// Puts the events together from pieces that can end anywhere.
#[derive(Default)]
struct Blocks {
    /// The line that has not ended yet.
    line: Vec<u8>,
    /// The data of the event that has not ended yet.
    data: Option<String>,
    /// The last letter was a `\r`, so a `\n` now is a part of the same line end.
    returned: bool,
    /// Letters that nobody has looked at yet.
    ahead: Vec<u8>,
}

impl Blocks {
    fn add(&mut self, piece: &[u8]) {
        self.ahead.extend_from_slice(piece);
    }

    fn next(&mut self) -> Result<Option<Value>, String> {
        let mut read = 0;
        let mut found = None;
        for &letter in &self.ahead {
            read += 1;
            let second = std::mem::replace(&mut self.returned, letter == b'\r') && letter == b'\n';
            if second {
                continue;
            }
            if letter != b'\r' && letter != b'\n' {
                self.line.push(letter);
                continue;
            }
            let line = std::mem::take(&mut self.line);
            if line.is_empty() {
                found = self.data.take().filter(|data| !data.is_empty());
                if found.is_some() {
                    break;
                }
            } else if let Some(data) = line.strip_prefix(b"data:") {
                let data = String::from_utf8_lossy(data);
                let data = data.trim_start();
                match &mut self.data {
                    Some(all) => {
                        all.push('\n');
                        all.push_str(data);
                    }
                    None => self.data = Some(data.into()),
                }
            }
        }
        self.ahead.drain(..read);
        if self.line.len() + self.data.as_ref().map_or(0, String::len) > EVENT_LIMIT {
            return Err("an event is too large".into());
        }
        let found = found.map(|data| serde_json::from_str(&data));
        found.transpose().map_err(|error| error.to_string())
    }
}

/// What a request carries, all at once.
struct Letter(Option<Bytes>);

impl Body for Letter {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        Poll::Ready(self.0.take().map(|bytes| Ok(Frame::data(bytes))))
    }

    fn is_end_stream(&self) -> bool {
        self.0.is_none()
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.0.as_ref().map_or(0, |bytes| bytes.len() as u64))
    }
}

/// Tokio's connection as hyper wants it.
struct Stream(TcpStream);

impl Read for Stream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        mut wanted: ReadBufCursor<'_>,
    ) -> Poll<std::io::Result<()>> {
        let mut room = [0; 16 * 1024];
        let size = room.len().min(wanted.remaining());
        let mut buffer = ReadBuf::new(&mut room[..size]);
        ready!(Pin::new(&mut self.0).poll_read(context, &mut buffer))?;
        wanted.put_slice(buffer.filled());
        Poll::Ready(Ok(()))
    }
}

impl Write for Stream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        letters: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(context, letters)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(context)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(context)
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::extract::RawQuery;
    use axum::http::HeaderMap;
    use axum::response::Html;
    use axum::routing::{get, post, put};
    use serde_json::json;

    use super::*;

    async fn serve(router: Router) -> Api {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, router).await });
        Api::new(port, "secret")
    }

    fn all(pieces: &[&str]) -> Vec<Value> {
        let mut blocks = Blocks::default();
        let mut found = vec![];
        for piece in pieces {
            blocks.add(piece.as_bytes());
            while let Some(event) = blocks.next().unwrap() {
                found.push(event);
            }
        }
        found
    }

    #[test]
    fn events_are_found_wherever_the_pieces_end() {
        let text = ": heartbeat\r\n\r\ndata: {\"a\":1}\r\n\r\nid: 4\ndata: {\"a\":\ndata: 2}\n\n";
        let whole = all(&[text]);
        assert_eq!(whole, [json!({ "a": 1 }), json!({ "a": 2 })]);
        let letters: Vec<_> = text.split("").collect();
        assert_eq!(all(&letters), whole);
    }

    #[test]
    fn an_event_that_makes_no_sense_is_an_error() {
        let mut blocks = Blocks::default();
        blocks.add(b"data: {\n\n");
        assert!(blocks.next().is_err());
    }

    #[tokio::test]
    async fn requests_carry_the_password_the_query_and_the_body() {
        let router = Router::new()
            .route(
                "/say",
                get(|headers: HeaderMap, RawQuery(query): RawQuery| async move {
                    let own = headers["authorization"].to_str().unwrap().to_owned();
                    axum::Json(json!([own, query]))
                }),
            )
            .route("/echo", post(|body: axum::Json<Value>| async { body }))
            .route("/done", put(|| async { StatusCode::NO_CONTENT }));
        let api = serve(router).await;
        let said: Value = api
            .get(
                "/say",
                &[("location[directory]", "/top/a b"), ("limit", "2")],
            )
            .await
            .unwrap();
        let query = "location%5Bdirectory%5D=%2Ftop%2Fa+b&limit=2";
        assert_eq!(said, json!(["Basic b3BlbmNvZGU6c2VjcmV0", query]));
        let long = json!({ "text": "long ".repeat(100_000) });
        assert_eq!(api.post::<Value>("/echo", &long).await.unwrap(), long);
        api.tell(Method::PUT, "/done", &json!({})).await.unwrap();
    }

    #[tokio::test]
    async fn a_refusal_says_what_went_wrong() {
        let missing = json!({ "_tag": "SessionNotFoundError" });
        let missing = (StatusCode::NOT_FOUND, axum::Json(missing));
        let router = Router::new()
            .route("/gone", get(|| async { missing }))
            .route("/page", get(|| async { Html("<p>") }))
            .route("/api/event", get(|| async { StatusCode::UNAUTHORIZED }));
        let api = serve(router).await;
        let gone = api.get::<Value>("/gone", &[]).await.unwrap_err();
        assert!(gone.is_missing_session() && !gone.is_missing_folder());
        assert_eq!(gone.to_string(), "OpenCode /gone failed (HTTP 404)");
        let page = api.get::<Value>("/page", &[]).await.unwrap_err();
        let expected = "OpenCode /page returned HTML instead of JSON; incompatible OpenCode API \
                        (HTTP 200)";
        assert_eq!(page.to_string(), expected);
        let events = api.events().await.err().unwrap();
        assert_eq!(events.to_string(), "OpenCode /api/event failed (HTTP 401)");
    }

    #[tokio::test]
    async fn events_come_one_by_one_until_the_connection_ends() {
        let router = Router::new().route(
            "/api/event",
            get(|| async {
                let text = "data: {\"n\":1}\n\ndata: {\"n\":2}\n\n";
                ([("content-type", "text/event-stream")], text)
            }),
        );
        let mut events = serve(router).await.events().await.unwrap();
        assert_eq!(events.next().await.unwrap(), json!({ "n": 1 }));
        assert_eq!(events.next().await.unwrap(), json!({ "n": 2 }));
        assert!(events.next().await.is_err());
    }
}
