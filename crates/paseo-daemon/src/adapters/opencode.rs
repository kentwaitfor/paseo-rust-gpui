//! OpenCode. The daemon starts the user's own `opencode` program as a web server that only this
//! machine can reach. The program keeps the sign-ins and the conversations, and this module never
//! reads the sign-ins.

mod background;
mod catalog;
mod details;
mod follower;
mod history;
mod http;
mod images;
mod metrics;
mod options;
mod prompt;
mod requests;
mod server;
mod talk;
mod timeline;
mod wire;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::future::BoxFuture;
use hyper::Method;
use paseo_core::agents::{
    About, Answer, Capabilities, Catalog, Change, Command, Config, Earlier, Mode, Prompt, Saved,
    Session,
};
use serde_json::{Map, Value, json};
use tokio::sync::{Mutex as AsyncMutex, mpsc};
use tokio::task::JoinHandle;
use uuid::Uuid;

use self::follower::Follower;
use self::http::{Api, Failure};
use self::server::Server;
use self::talk::{State, Talk};
use self::timeline::{Step, Timeline};
use super::child::lock;
use super::program::{Launch, installed};
use crate::providers::{
    Changed, Event, Extent, Handle, Opened, Opening, Past, Provider, ProviderError, Rewound, Row,
    Search,
};

pub const ID: &str = "opencode";

const VERSION_LIMIT: Duration = Duration::from_secs(5);
/// The first OpenCode 2 whose web server says everything that is needed.
const OLDEST: (u32, u32, u32) = (2, 0, 10);
/// The mode of a conversation that names none.
const USUAL_MODE: &str = "build";
/// Our entry among the instructions of a conversation.
const INSTRUCTIONS: &str = "/instructions/entries/paseo";
/// OpenCode lists no more conversations at once.
const PAGE: usize = 50;
const SCAN_LIMIT: usize = 500;

/// The agent's own tool servers are left out, because OpenCode shares its servers between all
/// conversations in a folder.
const CAPABILITIES: Capabilities = Capabilities {
    streaming: true,
    saved_sessions: true,
    session_list: true,
    changing_modes: true,
    mcp_servers: false,
    reasoning: true,
    tools: true,
    rewind_conversation: true,
    rewind_files: false,
    rewind_both: true,
    added_instructions: Some(true),
};

pub struct OpenCode {
    /// The usual program is `opencode`.
    pub launch: Launch,
    /// The user's own instructions for every agent. Empty if there are none.
    pub instructions: String,
    /// The daemon's own folder.
    pub home: PathBuf,
    /// The server that new conversations share. It ends with the last of them.
    pub server: AsyncMutex<Weak<Server>>,
}

impl OpenCode {
    /// Refuses versions that work in another way. `None` if OpenCode is not installed.
    async fn version(&self) -> Result<Option<()>, ProviderError> {
        let printed = self.launch.command().arg("--version").output();
        let printed = tokio::time::timeout(VERSION_LIMIT, printed).await;
        let slow = |_| ProviderError("OpenCode took too long to say its version".into());
        let Some(printed) = installed("OpenCode", printed.map_err(slow)?)? else {
            return Ok(None);
        };
        accept(&String::from_utf8_lossy(&printed.stdout)).map(Some)
    }

    /// The shared server. `None` if OpenCode is not installed. A `fresh` one knows the sign-ins
    /// that the user made since the last one started.
    async fn server(&self, fresh: bool) -> Result<Option<Arc<Server>>, ProviderError> {
        let mut shared = self.server.lock().await;
        let running = shared.upgrade().filter(|server| server.runs());
        if let Some(server) = running.filter(|_| !fresh) {
            return Ok(Some(server));
        }
        if self.version().await?.is_none() {
            return Ok(None);
        }
        let Some(server) = Server::start(&self.launch, &self.home).await? else {
            return Ok(None);
        };
        let server = Arc::new(server);
        *shared = Arc::downgrade(&server);
        Ok(Some(server))
    }

    async fn list(&self, cwd: &str) -> Result<Option<Catalog>, ProviderError> {
        let Some(server) = self.server(true).await? else {
            return Ok(None);
        };
        let catalog = catalog::catalog(&server.api, cwd).await;
        release(server).await;
        catalog.map(Some)
    }

    async fn converse(&self, opening: Opening) -> Result<Opened, ProviderError> {
        let server = self.server(false).await?;
        let server = server.ok_or_else(|| ProviderError("OpenCode is not installed".into()))?;
        let opened = self.converse_on(&server, opening).await;
        if opened.is_err() {
            release(server).await;
        }
        opened
    }

    async fn converse_on(
        &self,
        server: &Arc<Server>,
        opening: Opening,
    ) -> Result<Opened, ProviderError> {
        let environment = environment(&self.launch.for_agent(&opening));
        let Opening {
            cwd,
            config,
            resume,
            passing,
            ..
        } = opening;
        let api = &server.api;
        let options = config.provider_options.clone().unwrap_or_default();
        options::check(&options)?;
        let native = match &resume {
            Some(earlier) => go_on(api, &earlier.id, &config).await?,
            None => new_session(api, &cwd, &config, &options).await?,
        };
        // A conversation that cannot be used should not stay in OpenCode's list.
        let mut unused = Unused {
            api,
            session: resume.is_none().then(|| native.id.clone()),
        };
        let own = config.instructions.clone().unwrap_or_default();
        self.instruct(api, &native.id, &cwd, &own).await?;
        let modes = catalog::modes(api, &cwd).await?;
        let session = describe(&native, &cwd, &config, &own, modes);

        let (sender, events) = mpsc::channel(256);
        let (out, mut happened) = mpsc::unbounded_channel::<Event>();
        let thinking = native
            .model
            .as_ref()
            .and_then(|model| model.variant.clone());
        let state = State::new(out, native, thinking, options);
        let talk = Talk::new(api.clone(), cwd, self.home.clone(), environment, state);
        let talk = Arc::new(talk);
        let mut follower = Follower::new(Arc::clone(&talk)).await?;
        let connection = follower.begin().await?;
        let following = tokio::spawn(follower.follow(connection, server.watch()));
        tokio::spawn(async move {
            while let Some(event) = happened.recv().await {
                if sender.send(event).await.is_err() {
                    return;
                }
            }
        });
        unused.session = None;
        let handle = Conversation {
            talk,
            following,
            server: Mutex::new(Some(Arc::clone(server))),
            passing,
        };
        Ok(Opened {
            session,
            events,
            handle: Arc::new(handle),
        })
    }

    /// Gives the instructions to the conversation, and takes away those from before.
    async fn instruct(
        &self,
        api: &Api,
        session: &str,
        cwd: &str,
        own: &str,
    ) -> Result<(), ProviderError> {
        catalog::ready(api, cwd).await?;
        let path = format!("/api/experimental/session/{session}{INSTRUCTIONS}");
        let parts = [own, &self.instructions].map(str::trim);
        let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        if !parts.is_empty() {
            let body = json!({ "value": parts.join("\n\n") });
            return Ok(api.tell(Method::PUT, &path, &body).await?);
        }
        let all = path.trim_end_matches("/paseo");
        let all: wire::Answer<Vec<Value>> = api.get(all, &[]).await?;
        if all.data.iter().any(|entry| entry["key"] == "paseo") {
            api.delete(&path, &[]).await?;
        }
        Ok(())
    }

    async fn search(&self, search: Search) -> Result<Option<Vec<Earlier>>, ProviderError> {
        let Some(server) = self.server(false).await? else {
            return Ok(None);
        };
        let found = find(&server.api, search).await;
        release(server).await;
        Ok(Some(found?))
    }

    async fn read(&self, session: &str) -> Result<Option<Past>, ProviderError> {
        let Some(server) = self.server(false).await? else {
            return Ok(None);
        };
        let past = self.past_on(&server.api, session).await;
        release(server).await;
        past.map(Some)
    }

    async fn past_on(&self, api: &Api, session: &str) -> Result<Past, ProviderError> {
        let native = read_session(api, session).await?;
        let model = native.model.as_ref().map(wire::ModelRef::name);
        let metadata = json!({
            "provider": ID,
            "cwd": native.location.directory,
            "title": native.title,
            "modeId": native.agent,
            "model": model,
        });
        let mut rows = vec![];
        let mut timeline = Timeline::default();
        for message in history::all(api, session).await? {
            let at = i64::try_from(message.time.created).unwrap_or_default();
            let at = jiff::Timestamp::from_millisecond(at).unwrap_or_default();
            for step in timeline.read(std::slice::from_ref(&message)) {
                let item = match step {
                    Step::Row(item) => item,
                    Step::Picture(picture) => {
                        let (uri, mime) = (&picture.uri, &picture.mime);
                        images::shown(&self.home, uri, mime, &picture.call, picture.index).await
                    }
                };
                rows.push(Row {
                    item,
                    at: Some(format!("{at:.3}")),
                });
            }
        }
        Ok(Past {
            title: native.title.filter(|title| !title.is_empty()),
            metadata: metadata.as_object().cloned().unwrap_or_default(),
            rows,
        })
    }
}

/// Ends the server in good order if nobody else needs it.
async fn release(server: Arc<Server>) {
    if let Some(server) = Arc::into_inner(server) {
        server.close().await;
    }
}

/// Refuses an OpenCode that this module cannot talk to.
fn accept(printed: &str) -> Result<(), ProviderError> {
    let words = printed.trim();
    let number = words.strip_prefix("opencode ").unwrap_or(words).trim();
    let number = number.strip_prefix('v').unwrap_or(number);
    let mut parts = number.split(['.', '-', '+']).map(str::parse::<u32>);
    let mut next = || parts.next()?.ok();
    let version = (next(), next(), next());
    let (Some(major), Some(minor), Some(patch)) = version else {
        return Err(ProviderError(
            "This OpenCode does not say its version".into(),
        ));
    };
    match major {
        2 if (major, minor, patch) >= OLDEST => Ok(()),
        2 => Err(ProviderError(format!(
            "OpenCode {major}.{minor}.{patch} is too old for this Paseo integration. Update \
             OpenCode to 2.0.10 or newer, then refresh the provider in Paseo."
        ))),
        1 => Err(ProviderError(
            "This daemon cannot run OpenCode 1 yet. Update OpenCode to 2.0.10 or newer, then \
             refresh the provider in Paseo."
                .into(),
        )),
        _ => Err(ProviderError(format!(
            "Unsupported OpenCode major version {major}; supported versions are 1 and 2"
        ))),
    }
}

/// Every variable for the commands of one agent. OpenCode adds none of its own.
fn environment(launch: &Launch) -> Map<String, Value> {
    let mut all = Map::new();
    for (name, value) in std::env::vars_os() {
        if let (Some(name), Some(value)) = (name.to_str(), value.to_str()) {
            all.insert(name.into(), value.into());
        }
    }
    for (name, value) in launch.command().as_std().get_envs() {
        let Some(name) = name.to_str() else { continue };
        match value.and_then(|value| value.to_str()) {
            Some(value) => all.insert(name.into(), value.into()),
            None => all.shift_remove(name),
        };
    }
    all
}

async fn read_session(api: &Api, id: &str) -> Result<wire::Session, Failure> {
    let path = format!("/api/session/{id}");
    let answer: wire::Answer<wire::Session> = api.get(&path, &[]).await?;
    Ok(answer.data)
}

async fn new_session(
    api: &Api,
    cwd: &str,
    config: &Config,
    options: &Map<String, Value>,
) -> Result<wire::Session, ProviderError> {
    let mut body = json!({
        "location": { "directory": cwd },
        "agent": config.mode.as_deref().unwrap_or(USUAL_MODE),
        "permissions": options::permissions(options, config.tool_policy.as_ref()),
    });
    if let Some(model) = &config.model {
        body["model"] = json!(catalog::model_ref(model, config.thinking.as_deref())?);
    }
    let answer: wire::Answer<wire::Session> = api.post("/api/session", &body).await?;
    Ok(answer.data)
}

/// An earlier conversation, with what the user chose since.
async fn go_on(api: &Api, id: &str, config: &Config) -> Result<wire::Session, ProviderError> {
    let mut session = read_session(api, id).await?;
    let path = |what: &str| format!("/api/session/{id}/{what}");
    if let Some(mode) = &config.mode {
        let body = json!({ "agent": mode });
        api.tell(Method::POST, &path("agent"), &body).await?;
        session.agent = Some(mode.clone());
    }
    if config.model.is_some() || config.thinking.is_some() {
        let before = session.model.as_ref();
        let name = config.model.clone();
        let name = name.or_else(|| before.map(wire::ModelRef::name));
        let name = name.ok_or_else(talk::no_model)?;
        let thinking = config.thinking.clone();
        let thinking = thinking.or_else(|| before?.variant.clone());
        let model = catalog::model_ref(&name, thinking.as_deref())?;
        let body = json!({ "model": model });
        api.tell(Method::POST, &path("model"), &body).await?;
        session.model = Some(model);
    }
    Ok(session)
}

fn describe(
    native: &wire::Session,
    cwd: &str,
    config: &Config,
    own: &str,
    modes: Vec<Mode>,
) -> Session {
    let model = native.model.as_ref().map(wire::ModelRef::name);
    let thinking = native
        .model
        .as_ref()
        .and_then(|model| model.variant.clone());
    let mut metadata = json!({
        "provider": ID,
        "cwd": cwd,
        "title": null,
        "model": config.model,
        "thinkingOptionId": config.thinking,
        "modeId": config.mode,
    });
    if let Some(policy) = &config.tool_policy {
        metadata["toolPolicy"] = json!(policy);
    }
    if !own.is_empty() {
        metadata["systemPrompt"] = own.into();
    }
    let scope = model.as_deref().unwrap_or_default();
    let saved = Saved {
        id: native.id.clone(),
        native_handle: Some(native.id.as_str().into()),
        metadata: metadata.as_object().cloned().unwrap_or_default(),
    };
    Session {
        id: saved.id,
        native_handle: saved.native_handle,
        metadata: saved.metadata,
        mode: native.agent.clone(),
        modes,
        capabilities: CAPABILITIES,
        settings: options::settings(),
        usage_scope: Some(format!("{}:{scope}", Uuid::new_v4())),
        model,
        thinking,
        ..Session::default()
    }
}

async fn find(api: &Api, search: Search) -> Result<Vec<Earlier>, ProviderError> {
    let scan = search.scan.min(SCAN_LIMIT);
    let mut found: Vec<wire::Session> = vec![];
    let mut cursor: Option<String> = None;
    while found.len() < scan {
        let limit = PAGE.min(scan - found.len()).to_string();
        let mut query = vec![("limit", limit.as_str())];
        match (&cursor, &search.cwd) {
            (Some(cursor), _) => query.push(("cursor", cursor)),
            (None, Some(cwd)) => query.push(("directory", cwd)),
            (None, None) => {}
        }
        let page: wire::Page<wire::Session> = api.get("/api/session", &query).await?;
        found.extend(page.data);
        cursor = page.cursor.next;
        if cursor.is_none() {
            break;
        }
    }
    // The conversations of helpers belong to others.
    found.retain(|session| session.parent.is_none() && session.time.archived.is_none());
    let earlier = found.into_iter().take(search.limit).map(|session| {
        let changed = i64::try_from(session.time.updated).unwrap_or_default();
        let changed = jiff::Timestamp::from_millisecond(changed).unwrap_or_default();
        Earlier {
            id: session.id,
            cwd: session.location.directory,
            title: session.title,
            first_prompt: None,
            last_prompt: None,
            changed_at: format!("{changed:.3}"),
        }
    });
    Ok(earlier.collect())
}

/// Takes a new conversation away again if it was not opened.
struct Unused<'a> {
    api: &'a Api,
    session: Option<String>,
}

impl Drop for Unused<'_> {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            let api = self.api.clone();
            tokio::spawn(async move { remove(&api, &session).await });
        }
    }
}

async fn remove(api: &Api, session: &str) {
    if let Err(error) = api.delete(&format!("/api/session/{session}"), &[]).await {
        tracing::warn!(%error, "OpenCode kept a conversation that nobody needs");
    }
}

/// An open conversation with its server.
struct Conversation {
    talk: Arc<Talk>,
    following: JoinHandle<()>,
    /// `None` when it is closed.
    server: Mutex<Option<Arc<Server>>>,
    /// See [`Opening::passing`].
    passing: bool,
}

impl Drop for Conversation {
    fn drop(&mut self) {
        self.following.abort();
    }
}

impl Provider for OpenCode {
    fn about(&self) -> About {
        About {
            label: "OpenCode".into(),
            description: "Open-source coding assistant with multi-provider model support".into(),
            docs: Some("https://paseo.sh/docs/supported-providers/opencode".into()),
            ..About::default()
        }
    }

    fn catalog<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        Box::pin(self.list(cwd))
    }

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        Box::pin(self.converse(opening))
    }

    fn check(&self, options: &Map<String, Value>) -> Result<(), ProviderError> {
        options::check(options)
    }

    fn asks_nobody(&self, options: &Map<String, Value>) -> bool {
        options::accepts_all(options)
    }

    fn takes_instructions(&self) -> bool {
        true
    }

    fn earlier(
        &self,
        search: Search,
    ) -> BoxFuture<'_, Result<Option<Vec<Earlier>>, ProviderError>> {
        Box::pin(self.search(search))
    }

    fn past<'a>(
        &'a self,
        session: &'a str,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Past>, ProviderError>> {
        Box::pin(self.read(session))
    }
}

impl Handle for Conversation {
    fn prompt<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(self.talk.start(turn, prompt))
    }

    fn can_steer(&self) -> bool {
        true
    }

    fn steer<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<bool, ProviderError>> {
        Box::pin(self.talk.steer(turn, prompt))
    }

    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(self.talk.interrupt(turn))
    }

    fn answer<'a>(
        &'a self,
        request: &'a str,
        answer: &'a Answer,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(self.talk.answer(request, answer))
    }

    fn change<'a>(&'a self, change: &'a Change) -> BoxFuture<'a, Result<Changed, ProviderError>> {
        Box::pin(self.talk.change(change))
    }

    fn commands(&self) -> BoxFuture<'_, Result<Option<Vec<Command>>, ProviderError>> {
        let Talk { api, cwd, .. } = &*self.talk;
        Box::pin(async move { catalog::commands(api, cwd).await.map(Some) })
    }

    fn rewind<'a>(
        &'a self,
        message: &'a str,
        extent: Extent,
    ) -> BoxFuture<'a, Result<Rewound, ProviderError>> {
        Box::pin(async move {
            let files = match extent {
                Extent::Conversation => false,
                Extent::Both => true,
                Extent::Files => {
                    let why = "Provider does not support rewinding files";
                    return Err(ProviderError(why.into()));
                }
            };
            self.talk.rewind(message, files).await
        })
    }

    fn messages(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>> {
        Box::pin(self.talk.messages())
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.following.abort();
            let Some(server) = lock(&self.server).take() else {
                return;
            };
            if self.passing {
                remove(&self.talk.api, &self.talk.id).await;
            }
            release(server).await;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_versions_that_work_in_the_known_way_are_accepted() {
        for good in ["2.6.7", "opencode v2.0.10\n", "2.1.0-beta.3"] {
            assert!(accept(good).is_ok(), "{good}");
        }
        let error = |printed| accept(printed).unwrap_err().0;
        assert!(error("2.0.9").contains("2.0.9 is too old"));
        assert!(error("1.4.0").contains("OpenCode 1"));
        assert!(error("3.0.0").contains("major version 3"));
        assert!(error("nightly").contains("does not say"));
    }
}
