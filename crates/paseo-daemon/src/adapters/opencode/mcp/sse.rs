//! An older tool server: it answers on one long connection, and says there where it listens.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use hyper::Method;
use hyper::header::{ACCEPT, HeaderMap, HeaderValue};
use paseo_core::agents::RemoteServer;
use serde_json::Value;
use tokio::task::AbortHandle;

use super::super::super::child::{Refusal, Replies};
use super::super::http::{Api, Events, Failure, is_kind};
use super::remote::{address, path};
use super::{Heard, Problem, Way, canceled, hear, notice, request};

/// The limits are with those who ask.
const LONG: Duration = Duration::from_secs(365 * 24 * 60 * 60);

pub struct Listening {
    api: Api,
    /// Where the server takes messages.
    path: String,
    replies: Arc<Replies>,
    listening: AbortHandle,
}

impl Listening {
    pub async fn start(server: &RemoteServer) -> Result<Self, Problem> {
        let broken = |failure: Failure| Problem::Broken(failure.to_string());
        let (api, url) = address(server)?;
        let kinds = HeaderMap::from_iter([(ACCEPT, HeaderValue::from_static("text/event-stream"))]);
        let sent = api.send(Method::GET, path(&url), &[], None, Some(kinds));
        let (response, connection) = sent.await.map_err(broken)?;
        if !response.status().is_success() || !is_kind(&response, "text/event-stream") {
            let status = response.status().as_u16();
            return Err(Problem::Broken(format!(
                "SSE error: Non-200 status code ({status})"
            )));
        }
        let mut events = Events::of(path(&url), response, connection);
        let place = events.next_text().await.map_err(broken)?;
        let place = url.join(place.trim());
        let place = place.map_err(|error| Problem::Broken(error.to_string()))?;
        if place.origin() != url.origin() {
            let why = format!("Endpoint origin does not match connection origin: {place}");
            return Err(Problem::Broken(why));
        }
        let replies = Arc::<Replies>::default();
        let own = (Arc::clone(&replies), api.clone(), path(&place).to_owned());
        let listening = tokio::spawn(async move {
            let (replies, api, path) = own;
            while let Ok(text) = events.next_text().await {
                let Ok(message) = serde_json::from_str(&text) else {
                    continue;
                };
                match hear(message) {
                    Heard::Answer(id, answer) => replies.deliver(id, answer.map_err(refused)),
                    Heard::Asked(answer) => {
                        if let Err(error) = say(&api, &path, &answer).await {
                            tracing::debug!(%error, "a tool server did not take an answer");
                        }
                    }
                    Heard::Nothing => {}
                }
            }
            replies.close(&Refusal::Ended);
        });
        Ok(Self {
            api,
            path: path(&place).into(),
            replies,
            listening: listening.abort_handle(),
        })
    }
}

pub fn refused((code, message): (i64, String)) -> Refusal {
    Refusal::Refused { code, message }
}

pub fn problem(refusal: Refusal) -> Problem {
    match refusal {
        Refusal::Refused { code, message } => Problem::Refused { code, message },
        Refusal::Ended | Refusal::Lost(_) => {
            Problem::Broken("MCP error -32000: Connection closed".into())
        }
        Refusal::TimedOut => Problem::TimedOut,
    }
}

async fn say(api: &Api, path: &str, message: &Value) -> Result<(), Problem> {
    let sent = api.send(Method::POST, path, &[], Some(message), None).await;
    let (response, _) = sent.map_err(|failure| Problem::Broken(failure.to_string()))?;
    let status = response.status();
    match status.is_success() {
        true => Ok(()),
        false => Err(Problem::Broken(format!(
            "Error POSTing to endpoint (HTTP {})",
            status.as_u16()
        ))),
    }
}

impl Way for Listening {
    fn ask<'a>(&'a self, method: &'a str, params: Value) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async move {
            let (id, reply) = self.replies.expect().map_err(problem)?;
            let mut asked = Asked {
                way: self,
                id,
                over: false,
            };
            let answer = match say(&self.api, &self.path, &request(id, method, params)).await {
                Ok(()) => reply.wait(LONG).await.map_err(problem),
                Err(error) => Err(error),
            };
            asked.over = true;
            answer
        })
    }

    fn tell<'a>(&'a self, method: &'a str, params: Value) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move { say(&self.api, &self.path, &notice(method, params)).await })
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.listening.abort();
            self.replies.close(&Refusal::Ended);
        })
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.listening.abort();
    }
}

/// Tells the server if nobody waits for the answer any more.
struct Asked<'a> {
    way: &'a Listening,
    id: u64,
    over: bool,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        if self.over {
            return;
        }
        let (api, path, id) = (self.way.api.clone(), self.way.path.clone(), self.id);
        tokio::spawn(async move { say(&api, &path, &canceled(id)).await });
    }
}
