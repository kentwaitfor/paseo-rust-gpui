//! OpenCode. The daemon starts the user's own `opencode` program as a web server that only this
//! machine can reach. The program keeps the sign-ins and the conversations, and this module never
//! reads the sign-ins.

mod background;
mod bridge;
mod catalog;
mod children;
mod details;
mod follower;
mod form;
mod history;
pub(super) mod http;
mod images;
mod link;
mod mcp;
mod metrics;
mod options;
mod plugin;
mod prompt;
mod requests;
mod resting;
mod server;
mod service;
#[cfg(test)]
mod stand_in;
mod talk;
mod timeline;
mod wire;

use std::path::PathBuf;

pub use plugin::unpack_first;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::future::BoxFuture;
use hyper::Method;
use paseo_core::agents::{
    About, Answer, Capabilities, Catalog, Change, Command, Config, Earlier, Mode, Prompt, Saved,
    Session, Setting,
};
use paseo_core::program_updates;
use paseo_core::timeline::Item;
use serde_json::{Map, Value, json};
use tokio::sync::{Mutex as AsyncMutex, OnceCell, mpsc};
use tokio::task::JoinHandle;
use uuid::Uuid;

use self::bridge::Tools;
use self::follower::Follower;
use self::http::{Api, Failure};
use self::link::Binding;
use self::server::Server;
use self::service::{Choice, Surroundings};
use self::talk::{State, Talk};
use self::timeline::{Step, Timeline};
use super::child::lock;
use super::installed as program_text;
use super::program::{Launch, installed};
use super::updater;
use crate::providers::{
    Changed, Event, Extent, Handle, Installation, Opened, Opening, Pages, Past, Provider,
    ProviderError, Report, Rewound, Row, Search, Stop, Updater,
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

const PAGES: Pages = Pages {
    install: "https://opencode.ai/docs/",
    update: None,
};

const UPDATED: &str = "OpenCode is updated. Restart the Paseo daemon to use the new version; \
                       agents keep the running OpenCode server until then.";

const CAPABILITIES: Capabilities = Capabilities {
    streaming: true,
    saved_sessions: true,
    session_list: true,
    changing_modes: true,
    mcp_servers: true,
    reasoning: true,
    tools: true,
    rewind_conversation: true,
    rewind_files: false,
    rewind_both: true,
    added_instructions: Some(true),
    web_servers: None,
};

pub struct OpenCode {
    /// The usual program is `opencode`.
    pub launch: Launch,
    /// The user's own instructions for every agent. Empty if there are none.
    pub instructions: String,
    /// The daemon's own folder.
    pub home: PathBuf,
    pub server: Shared,
}

/// The server that new conversations share.
pub struct Shared {
    /// The daemon's own variables.
    inherited: fn(&str) -> Option<String>,
    /// It stays until the settings change.
    choice: OnceCell<Choice>,
    current: AsyncMutex<Current>,
}

#[derive(Default)]
struct Current {
    server: Weak<Server>,
    /// Our own server ends with its last conversation, but the connection to another one stays.
    joined: Option<Arc<Server>>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            // No test may find the OpenCode of whoever runs it.
            inherited: if cfg!(test) {
                |_| None
            } else {
                |name| std::env::var(name).ok()
            },
            choice: OnceCell::new(),
            current: AsyncMutex::default(),
        }
    }
}

/// It has no [`Checker`](crate::providers::Checker), because only OpenCode itself knows how it was installed.
impl Updater for OpenCode {
    fn update<'a>(
        &'a self,
        report: Report<'a>,
        stop: Stop,
    ) -> BoxFuture<'a, Result<program_updates::Outcome, ProviderError>> {
        Box::pin(async move {
            if self.launch.find().is_none() {
                let missing = "OpenCode is not installed".into();
                return Ok(program_updates::Outcome::Failed(missing));
            }
            let shown = self.launch.path();
            updater::run(
                &self.launch,
                &shown,
                "upgrade",
                UPDATED.into(),
                report,
                stop,
            )
            .await
        })
    }
}

impl OpenCode {
    async fn look(&self) -> Result<Installation, ProviderError> {
        if self.launch.find().is_none() {
            return Ok(Installation::Missing);
        }
        let printed = program_text::version(&self.launch).await;
        let printed = printed.map_err(|failure| ProviderError(failure.message))?;
        let line = printed.lines().next().unwrap_or_default().trim();
        let version = match line.split_once(char::is_whitespace) {
            Some((name, version)) if name.eq_ignore_ascii_case("opencode") => version.trim(),
            _ => line,
        };
        let version = Some(version.to_owned()).filter(|version| !version.is_empty());
        Ok(Installation::Present { version })
    }

    /// For people who look for a fault.
    async fn describe(&self) -> String {
        match service::choose(&self.surroundings()).await {
            Ok(Choice::Own) => {}
            Ok(Choice::Named(place) | Choice::Found(place)) => {
                return format!("OpenCode server: {}", place.shown());
            }
            Err(error) => return format!("OpenCode\n  Error: {error}"),
        }
        let mut report = program_text::report("OpenCode", "opencode", &self.launch).await;
        let signed_in = if self.launch.find().is_none() {
            "Not checked".into()
        } else {
            // What OpenCode itself tells anybody who asks. It names providers, but no secrets.
            let launch = self.launch.without_environment();
            match program_text::ask(&launch, &["auth", "list"]).await {
                Ok(printed) => {
                    let text = match printed.stdout.trim() {
                        "" => printed.stderr.trim(),
                        text => text,
                    };
                    match text {
                        "" => "(empty)".into(),
                        text => format!("\n    {}", text.replace('\n', "\n    ")),
                    }
                }
                Err(failure) => format!("Error - {}", failure.described()),
            }
        };
        report.push_str(&format!("\n  Auth: {signed_in}"));
        report
    }

    fn surroundings(&self) -> Surroundings {
        Surroundings {
            settings: self.launch.environment.clone(),
            inherited: self.server.inherited,
        }
    }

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
        let around = self.surroundings();
        let choice = service::choose(&around);
        let choice = self.server.choice.get_or_try_init(|| choice).await?;
        let mut shared = self.server.current.lock().await;
        let running = shared.server.upgrade().filter(|server| server.runs());
        if let Some(server) = running.filter(|server| !fresh || server.is_joined()) {
            return Ok(Some(server));
        }
        shared.joined = None;
        let place = match choice {
            Choice::Own => None,
            Choice::Named(place) => Some((place, true)),
            Choice::Found(place) => Some((place, false)),
        };
        if let Some((place, is_named)) = place {
            let server = Server::join(place, is_named, &self.home, &around).await?;
            let server = Arc::new(server);
            shared.server = Arc::downgrade(&server);
            shared.joined = Some(Arc::clone(&server));
            return Ok(Some(server));
        }
        if self.version().await?.is_none() {
            return Ok(None);
        }
        let Some(server) = Server::start(&self.launch, &self.home, &around).await? else {
            return Ok(None);
        };
        let server = Arc::new(server);
        shared.server = Arc::downgrade(&server);
        Ok(Some(server))
    }

    async fn list(&self, cwd: &str) -> Result<Option<Catalog>, ProviderError> {
        let Some(server) = self.server(true).await? else {
            return Ok(None);
        };
        let catalog = async {
            if server.is_joined() {
                catalog::ready(&server.api, cwd).await?;
                server.link.refresh(cwd).await?;
            }
            catalog::catalog(&server.api, cwd).await
        };
        let catalog = catalog.await;
        release(server).await;
        catalog.map(Some)
    }

    async fn converse(&self, mut opening: Opening) -> Result<Opened, ProviderError> {
        let environment = environment(&self.launch.for_agent(&opening));
        let servers = opening.config.tool_servers.take().unwrap_or_default();
        let tools = Tools::connect(servers, &opening.cwd, &environment).await?;
        let tools = Arc::new(tools);
        let opened = self.converse_with(&tools, environment, opening).await;
        if opened.is_err() {
            tools.close().await;
        }
        opened
    }

    async fn converse_with(
        &self,
        tools: &Arc<Tools>,
        environment: Map<String, Value>,
        opening: Opening,
    ) -> Result<Opened, ProviderError> {
        let server = self.server(false).await?;
        let server = server.ok_or_else(|| ProviderError("OpenCode is not installed".into()))?;
        let opened = self.converse_on(&server, tools, environment, opening).await;
        if opened.is_err() {
            release(server).await;
        }
        opened
    }

    async fn converse_on(
        &self,
        server: &Arc<Server>,
        tools: &Arc<Tools>,
        environment: Map<String, Value>,
        opening: Opening,
    ) -> Result<Opened, ProviderError> {
        let Opening {
            title,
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
            None => new_session(api, &cwd, title.as_deref(), &config, &options).await?,
        };
        // A conversation that cannot be used should not stay in OpenCode's list.
        let mut unused = Unused {
            api,
            session: resume.is_none().then(|| native.id.clone()),
        };
        let (link, tools) = (Arc::clone(&server.link), Arc::clone(tools));
        let binding = Binding::new(link, &native.id, &cwd, tools, environment)?;
        // The plugin looks for the tools of a conversation when its first turn begins.
        binding.renew().await?;
        let own = config.instructions.clone().unwrap_or_default();
        self.instruct(api, &native.id, &cwd, &own).await?;
        let modes = catalog::modes(api, &cwd).await?;
        let saved = saved(&native.id, &cwd, title.as_deref(), &config, &own);

        let (sender, events) = mpsc::channel(256);
        let (out, mut happened) = mpsc::unbounded_channel::<Event>();
        let thinking = native
            .model
            .as_ref()
            .and_then(|model| model.variant.clone());
        let state = State::new(out, native, thinking, options, saved);
        let talk = Talk::new(api.clone(), cwd, self.home.clone(), binding, state);
        let talk = Arc::new(talk);
        let mut follower = Follower::new(Arc::clone(&talk)).await?;
        let connection = follower.begin().await?;
        lock(&talk.state).is_open = true;
        // OpenCode can say more about the model by now.
        let session = describe(&lock(&talk.state), modes);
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
                    // The daemon that sent it may not be this one.
                    Step::Row(Item::UserMessage {
                        text,
                        message_id,
                        images,
                        ..
                    }) => Item::UserMessage {
                        text,
                        message_id,
                        client_message_id: None,
                        images,
                    },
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
            model,
            mode: native.agent,
            metadata: metadata.as_object().cloned().unwrap_or_default(),
            rows,
            ..Past::default()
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
    title: Option<&str>,
    config: &Config,
    options: &Map<String, Value>,
) -> Result<wire::Session, ProviderError> {
    let mut body = json!({
        "location": { "directory": cwd },
        "agent": config.mode.as_deref().unwrap_or(USUAL_MODE),
        "permissions": options::permissions(options, config.tool_policy.as_ref()),
    });
    // Without one OpenCode asks the model for a title.
    if let Some(title) = title {
        body["title"] = title.into();
    }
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

/// How to go back to the conversation.
fn saved(id: &str, cwd: &str, title: Option<&str>, config: &Config, own: &str) -> Saved {
    let mut metadata = json!({ "provider": ID, "cwd": cwd });
    if let Some(title) = title {
        metadata["title"] = title.into();
    }
    let chosen = [
        ("model", &config.model),
        ("thinkingOptionId", &config.thinking),
        ("modeId", &config.mode),
    ];
    for (name, value) in chosen {
        if let Some(value) = value {
            metadata[name] = value.as_str().into();
        }
    }
    if let Some(options) = config.provider_options.as_ref().filter(|o| !o.is_empty()) {
        metadata["providerOptions"] = json!(options);
    }
    if let Some(policy) = &config.tool_policy {
        metadata["toolPolicy"] = json!(policy);
    }
    if !own.is_empty() {
        metadata["systemPrompt"] = own.into();
    }
    Saved {
        id: id.into(),
        native_handle: Some(id.into()),
        metadata: metadata.as_object().cloned().unwrap_or_default(),
    }
}

fn describe(state: &State, modes: Vec<Mode>) -> Session {
    let native = &state.session;
    let model = native.model.as_ref().map(wire::ModelRef::name);
    let scope = model.as_deref().unwrap_or_default();
    let saved = state.saved.clone();
    Session {
        id: saved.id,
        native_handle: saved.native_handle,
        metadata: saved.metadata,
        mode: native.agent.clone(),
        modes,
        capabilities: CAPABILITIES,
        settings: options::settings(),
        usage_scope: Some(format!("{}:{scope}", Uuid::new_v4())),
        thinking: native
            .model
            .as_ref()
            .and_then(|model| model.variant.clone()),
        model,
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
        self.talk.end();
    }
}

impl Provider for OpenCode {
    /// For OpenCode, the request may just be over already.
    fn answered_in_vain(&self, _: &str) -> Result<(), ProviderError> {
        Ok(())
    }

    fn reopens_in_turn(&self) -> bool {
        true
    }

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

    fn is_there(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async { Ok(program_text::is_there(&self.launch).await) })
    }

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        Box::pin(self.converse(opening))
    }

    fn pages(&self) -> Option<Pages> {
        Some(PAGES)
    }

    fn inspect(&self) -> BoxFuture<'_, Result<Installation, ProviderError>> {
        Box::pin(self.look())
    }

    fn updater(&self) -> Option<&dyn Updater> {
        Some(self)
    }

    fn report(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { Some(self.describe().await) })
    }

    fn check(&self, options: &Map<String, Value>) -> Result<(), ProviderError> {
        options::check(options)
    }

    fn asks_nobody(&self, options: &Map<String, Value>) -> bool {
        options::accepts_all(options)
    }

    fn silencer(&self) -> Option<&'static str> {
        Some(options::AUTO_ACCEPT)
    }

    fn modernize(&self, mode: &mut Option<String>, options: &mut Map<String, Value>) {
        options::modernize(mode, options);
    }

    fn settings_before<'a>(
        &'a self,
        _config: &'a Config,
    ) -> BoxFuture<'a, Result<Option<Vec<Setting>>, ProviderError>> {
        Box::pin(async { Ok(Some(options::settings())) })
    }

    fn takes_tool_servers(&self) -> bool {
        true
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
    ) -> BoxFuture<'a, Result<Option<Prompt>, ProviderError>> {
        Box::pin(async { self.talk.answer(request, answer).await.map(|()| None) })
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

    fn can_stop_work(&self) -> bool {
        true
    }

    fn stop_work<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        let Talk {
            api, cwd, shells, ..
        } = &*self.talk;
        Box::pin(shells.stop(api, cwd, id))
    }

    fn stays_after_end(&self) -> bool {
        true
    }

    fn can_stop(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        let is_last = |server: &Arc<Server>| Arc::strong_count(server) == 1;
        let ends_server = lock(&self.server).as_ref().is_some_and(is_last);
        Box::pin(
            async move { Ok(!self.is_over() && resting::rests(&self.talk, ends_server).await?) },
        )
    }

    fn is_over(&self) -> bool {
        let has_ended = |server: &Arc<Server>| !server.runs();
        lock(&self.talk.state).is_over() || lock(&self.server).as_ref().is_some_and(has_ended)
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.following.abort();
            self.talk.end();
            let Some(server) = lock(&self.server).take() else {
                return;
            };
            self.talk.binding.end().await;
            if self.passing {
                remove(&self.talk.api, &self.talk.id).await;
            }
            release(server).await;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::stand_in::StandIn;
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::providers::What;
    use paseo_core::agents::Outcome;
    use paseo_core::agents::subagents::{Change as Subagent, Status};

    /// OpenCode's stand-in with an open conversation.
    struct Scene {
        opencode: OpenCode,
        server: StandIn,
        opened: Opened,
        folder: TestFolder,
    }

    impl Scene {
        async fn open(options: Value) -> Self {
            let server = StandIn::start().await;
            let launch = server.launch();
            Self::with(server, launch, options).await
        }

        async fn with(server: StandIn, launch: Launch, options: Value) -> Self {
            let folder = TestFolder::new();
            let opencode = OpenCode {
                launch,
                instructions: "Be kind.".into(),
                home: folder.0.clone(),
                server: Shared::default(),
            };
            let opening = Opening {
                title: Some("Named".into()),
                cwd: folder.0.to_string_lossy().into_owned(),
                config: Config {
                    provider_options: options.as_object().cloned(),
                    ..Config::default()
                },
                ..Opening::default()
            };
            let opened = opencode.open(opening).await.unwrap();
            Self {
                opencode,
                server,
                opened,
                folder,
            }
        }

        async fn say(&self, turn: &str, text: &str) {
            let mut prompt = Prompt::from(text);
            prompt.ids = vec![format!("own {turn}")];
            self.opened.handle.prompt(turn, &prompt).await.unwrap();
        }

        /// What happens up to the event that `is_last` knows.
        async fn until(&mut self, is_last: impl Fn(&What) -> bool) -> Vec<Event> {
            let mut all = vec![];
            loop {
                let next = tokio::time::timeout(Duration::from_secs(10), self.opened.events.recv());
                let event = next.await.unwrap().unwrap();
                let last = is_last(&event.what);
                all.push(event);
                if last {
                    return all;
                }
            }
        }

        async fn end(&mut self) -> Outcome {
            match self.until(is_end).await.pop().unwrap().what {
                What::Ended(outcome) => outcome,
                _ => unreachable!(),
            }
        }

        async fn asked(&mut self) -> String {
            let asked = self.until(|what| matches!(what, What::Asked(_))).await;
            match &asked.last().unwrap().what {
                What::Asked(request) => request.id.clone(),
                _ => unreachable!(),
            }
        }
    }

    fn is_end(what: &What) -> bool {
        matches!(what, What::Ended(_))
    }

    fn said(events: &[Event]) -> String {
        let texts = events.iter().filter_map(|event| match &event.what {
            What::Item(Item::AssistantMessage { text, .. }) => Some(text.as_str()),
            _ => None,
        });
        texts.collect()
    }

    fn is_canceled(outcome: &Outcome) -> bool {
        matches!(outcome, Outcome::Canceled { .. })
    }

    #[tokio::test]
    async fn a_service_that_runs_already_is_used_and_goes_on_without_us() {
        let server = StandIn::start().await;
        let launch = server.as_service();
        let mut scene = Scene::with(server, launch, json!({})).await;
        assert!(plugin::is_installed(&scene.server.settings()));
        scene.say("1", "Hello").await;
        assert_eq!(said(&scene.until(is_end).await), "HEARD: Hello");
        let bind = "POST /api/rpc/paseo.bridge/bind";
        let bound = scene.server.asked_for(bind);
        assert!(bound.len() > 1 && bound.iter().all(|body| *body == bound[0]));
        assert_eq!(bound[0]["input"]["sessionID"], "ses_1");

        // A new list comes from the same server.
        let list = scene.opencode.list("/top/work").await;
        assert!(list.unwrap_err().0.contains("no connected providers"));
        let refresh = "POST /api/rpc/paseo.bridge/refresh";
        assert_eq!(scene.server.asked_for(refresh).len(), 1);

        scene.say("2", "SLOW").await;
        scene.server.stop().await;
        let Outcome::Failed { error, .. } = scene.end().await else {
            panic!("the turn went on");
        };
        assert!(error.ends_with("stopped accepting connections"), "{error}");
        scene.opened.handle.close().await;
    }

    #[tokio::test]
    async fn the_plugin_forgets_a_conversation_that_is_closed() {
        let scene = Scene::open(json!({})).await;
        scene.opened.handle.close().await;
        let forget = "POST /api/rpc/paseo.bridge/unbind";
        assert_eq!(scene.server.asked_for(forget).len(), 1);
    }

    #[tokio::test]
    async fn a_turn_says_every_word_once_and_names_the_message() {
        let mut scene = Scene::open(json!({})).await;
        let body = scene.server.asked_for("POST /api/session")[0].clone();
        assert_eq!(
            (&body["title"], &body["agent"]),
            (&"Named".into(), &"build".into())
        );
        let path = "PUT /api/experimental/session/ses_1/instructions/entries/paseo";
        assert_eq!(scene.server.asked_for(path)[0]["value"], "Be kind.");
        scene.say("1", "hello").await;
        let events = scene.until(is_end).await;
        assert_eq!(said(&events), "HEARD: hello");
        let named = What::Named {
            messages: vec!["own 1".into()],
            name: "msg_1".into(),
            text: "hello".into(),
        };
        assert!(events.iter().any(|event| event.what == named));
        let end = &events.last().unwrap().what;
        assert!(matches!(end, What::Ended(Outcome::Completed { .. })));
        assert_eq!(scene.opened.handle.messages().await.unwrap(), ["msg_1"]);
    }

    #[tokio::test]
    async fn nothing_is_lost_or_said_twice_when_the_connection_breaks() {
        let mut scene = Scene::open(json!({})).await;
        scene.say("1", "LONG").await;
        let mut events = scene.until(|what| matches!(what, What::Item(_))).await;
        scene.server.break_connections();
        scene.server.finish_answer();
        events.extend(scene.until(is_end).await);
        assert_eq!(said(&events), "One two three");
        // The new connection needs the agent's variables again.
        let path = "PUT /api/session/ses_1/environment";
        assert_eq!(scene.server.asked_for(path).len(), 2);
    }

    #[tokio::test]
    async fn a_failure_and_a_stop_end_the_turn() {
        let mut scene = Scene::open(json!({})).await;
        scene.say("1", "BROKEN").await;
        let failed = Outcome::Failed {
            error: "No more".into(),
            code: Some("429".into()),
            details: None,
        };
        assert_eq!(scene.end().await, failed);
        scene.say("2", "SLOW").await;
        let second = scene.opened.handle.prompt("3", &"hello".into()).await;
        let second = second.unwrap_err().0;
        assert_eq!(second, "OpenCode session already has an active turn");
        scene.opened.handle.interrupt("2").await.unwrap();
        assert!(is_canceled(&scene.end().await));
        // It is over already.
        scene.opened.handle.interrupt("2").await.unwrap();
    }

    #[tokio::test]
    async fn a_turn_without_the_answer_in_the_wanted_form_fails() {
        let mut scene = Scene::open(json!({})).await;
        let form = json!({ "type": "object" });
        let mut prompt = Prompt::from("hello");
        prompt.form = Some(form.clone());
        scene.opened.handle.prompt("1", &prompt).await.unwrap();
        let events = scene.until(is_end).await;
        assert_eq!(said(&events), "");
        let end = &events.last().unwrap().what;
        assert!(matches!(end, What::Ended(Outcome::Failed { error, .. })
            if error.contains("required structured output")));
        let path = "POST /api/session/ses_1/prompt";
        let sent = scene.server.asked_for(path)[0]["metadata"]["paseoOutputSchema"].clone();
        assert_eq!(sent, form);
        scene.say("2", "hello").await;
        assert_eq!(said(&scene.until(is_end).await), "HEARD: hello");
    }

    #[tokio::test]
    async fn the_user_is_asked_and_the_answer_counts_once() {
        let mut scene = Scene::open(json!({})).await;
        scene.say("1", "RUN").await;
        let id = scene.asked().await;
        let handle = Arc::clone(&scene.opened.handle);
        handle.answer(&id, &talk::yes()).await.unwrap();
        let again = handle.answer(&id, &talk::yes()).await.unwrap_err();
        assert_eq!(again.0, format!("No pending request {id}"));
        assert!(matches!(scene.end().await, Outcome::Completed { .. }));
        let path = format!("POST /api/session/ses_1/permission/{id}/reply");
        assert_eq!(scene.server.asked_for(&path)[0]["decision"], "once");

        scene.say("2", "RUN").await;
        let id = scene.asked().await;
        let no = Answer::Deny {
            selected_action_id: None,
            message: None,
            interrupt: None,
        };
        handle.answer(&id, &no).await.unwrap();
        // OpenCode calls this a shutdown, after which a turn would go on.
        assert!(is_canceled(&scene.end().await));
    }

    #[tokio::test]
    async fn a_request_that_somebody_else_answered_goes_away() {
        let mut scene = Scene::open(json!({})).await;
        scene.say("1", "RUN").await;
        let id = scene.asked().await;
        scene.server.answer_permission("once");
        let events = scene.until(is_end).await;
        let answered = |event: &Event| {
            matches!(&event.what, What::Answered { request, answer: Answer::Allow { .. } }
                if *request == id)
        };
        assert_eq!(events.iter().filter(|event| answered(event)).count(), 1);
    }

    #[tokio::test]
    async fn nobody_is_asked_while_everything_is_accepted() {
        let mut scene = Scene::open(json!({ "auto_accept": true })).await;
        scene.say("1", "RUN").await;
        let events = scene.until(is_end).await;
        assert!(
            !events
                .iter()
                .any(|event| matches!(event.what, What::Asked(_)))
        );

        let options = |on: bool| {
            let options = json!({ "auto_accept": on });
            Change::Options(options.as_object().cloned().unwrap())
        };
        let handle = Arc::clone(&scene.opened.handle);
        handle.change(&options(false)).await.unwrap();
        scene.say("2", "RUN").await;
        scene.asked().await;
        // Whatever waits is accepted, too.
        handle.change(&options(true)).await.unwrap();
        assert!(matches!(scene.end().await, Outcome::Completed { .. }));
    }

    #[tokio::test]
    async fn a_turn_that_nobody_asked_for_is_shown() {
        let mut scene = Scene::open(json!({})).await;
        scene.server.work_alone();
        let events = scene.until(is_end).await;
        let began = events.iter().find(|event| event.what == What::Began);
        assert!(!began.unwrap().turn.is_empty());
        assert_eq!(said(&events), "Done");
    }

    #[tokio::test]
    async fn the_end_of_the_server_ends_the_conversation() {
        let mut scene = Scene::open(json!({})).await;
        scene.say("1", "SLOW").await;
        scene.server.end_program();
        let Outcome::Failed { error, .. } = scene.end().await else {
            panic!("the turn did not fail");
        };
        assert!(
            error.starts_with("OpenCode helper server exited"),
            "{error}"
        );
        while scene.opened.events.recv().await.is_some() {}
        let after = scene.opened.handle.prompt("2", &"hello".into()).await;
        assert!(after.is_err());
    }

    #[tokio::test]
    async fn an_earlier_conversation_goes_on_and_its_old_rows_are_not_told_again() {
        let mut scene = Scene::open(json!({})).await;
        scene.server.start_helper("ses_helper1", "ses_1");
        scene.server.helper_says("ses_helper1", &["One"]);
        scene.server.finish_helper("ses_helper1", "One");
        scene.until(is_done).await;
        scene.say("1", "hello").await;
        scene.end().await;
        let session = scene.opened.session.clone();
        scene.opened.handle.close().await;
        let past = scene.opencode.past(&session.id, "").await.unwrap().unwrap();
        assert_eq!(past.rows.len(), 2);
        assert_eq!(past.title.as_deref(), Some("Named"));
        let opening = Opening {
            cwd: scene.folder.0.to_string_lossy().into_owned(),
            resume: Some(session),
            ..Opening::default()
        };
        scene.opened = scene.opencode.open(opening).await.unwrap();
        scene.say("2", "again").await;
        let events = scene.until(is_end).await;
        assert_eq!(said(&events), "HEARD: again");
        assert!(helpers(&events).is_empty());
        assert_eq!(scene.server.asked_for("POST /api/session").len(), 1);
        // The conversation stays in OpenCode's list.
        scene.opened.handle.close().await;
        assert!(
            scene
                .server
                .asked_for("DELETE /api/session/ses_1")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn going_back_stops_the_turn_first() {
        let mut scene = Scene::open(json!({})).await;
        scene.say("1", "SLOW").await;
        let handle = Arc::clone(&scene.opened.handle);
        let rewound = handle.rewind("msg_1", Extent::Both).await.unwrap();
        assert_eq!(rewound.cut, Some(paseo_core::timeline::Cut::AtTarget));
        let asked = scene
            .server
            .asked_for("POST /api/session/ses_1/revert/stage");
        assert_eq!(asked[0], json!({ "messageID": "msg_1", "files": true }));
        assert!(is_canceled(&scene.end().await));
        assert!(handle.rewind("msg_1", Extent::Files).await.is_err());
    }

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

    /// Short words for what is told about helpers.
    fn helpers(events: &[Event]) -> Vec<String> {
        let changes = events.iter().filter_map(|event| match &event.what {
            What::Subagent(change) => Some(match change {
                Subagent::Described(about) => {
                    format!("{} {:?}", about.id, about.status.unwrap())
                }
                Subagent::Item { id, item, at } => match item {
                    Item::AssistantMessage { text, .. } => {
                        format!("{id} says {text:?}{}", at.as_deref().unwrap_or_default())
                    }
                    _ => unreachable!(),
                },
                Subagent::Removed { id } => format!("{id} is gone"),
            }),
            _ => None,
        });
        changes.collect()
    }

    fn is_done(what: &What) -> bool {
        matches!(what, What::Subagent(Subagent::Described(about))
            if about.status == Some(Status::Completed))
    }

    #[tokio::test]
    async fn a_helper_says_every_word_once_also_when_the_connection_breaks() {
        let mut scene = Scene::open(json!({})).await;
        scene.server.start_helper("ses_helper1", "ses_1");
        scene.server.helper_says("ses_helper1", &["One ", "two "]);
        let says = |what: &What| matches!(what, What::Subagent(Subagent::Item { .. }));
        let mut events = scene.until(says).await;
        scene.server.start_helper("ses_helper2", "ses_helper1");
        events.extend(scene.until(|what| matches!(what, What::Subagent(_))).await);
        scene.server.break_connections();
        scene.server.finish_helper("ses_helper1", "One two three");
        events.extend(scene.until(is_done).await);
        events.extend(scene.until(says).await);
        assert_eq!(
            helpers(&events),
            [
                "ses_helper1 Running",
                "ses_helper1 says \"One two \"",
                "ses_helper2 Running",
                "ses_helper1 Completed",
                "ses_helper1 says \"three\"1970-01-01T00:00:02.000Z",
            ]
        );
        // Those that a helper started go with it.
        scene.server.delete_helper("ses_helper1");
        scene.server.start_helper("ses_helper3", "ses_1");
        let events = scene
            .until(|what| matches!(what, What::Subagent(Subagent::Described(_))))
            .await;
        assert_eq!(
            helpers(&events),
            [
                "ses_helper2 is gone",
                "ses_helper1 is gone",
                "ses_helper3 Running"
            ]
        );
        let path = "PUT /api/session/ses_helper1/environment";
        assert_eq!(scene.server.asked_for(path).len(), 2);
    }

    #[tokio::test]
    async fn a_helper_asks_the_user_and_a_no_does_not_end_the_turn_of_the_agent() {
        let mut scene = Scene::open(json!({})).await;
        scene.say("1", "LONG").await;
        scene.server.start_helper("ses_helper1", "ses_1");
        scene.server.helper_asks("ses_helper1");
        let id = scene.asked().await;
        assert_eq!(id, "per_helper");
        let no = Answer::too_late("No");
        scene.opened.handle.answer(&id, &no).await.unwrap();
        let path = "POST /api/session/ses_helper1/permission/per_helper/reply";
        assert_eq!(scene.server.asked_for(path)[0]["decision"], "reject");
        scene.server.finish_answer();
        assert!(matches!(scene.end().await, Outcome::Completed { .. }));
    }

    #[tokio::test]
    async fn opencode_stays_while_something_goes_on_or_waits() {
        let mut scene = Scene::open(json!({})).await;
        let handle = Arc::clone(&scene.opened.handle);
        assert_eq!(handle.can_stop().await, Ok(true));
        scene.say("1", "LONG").await;
        assert_eq!(handle.can_stop().await, Ok(false));
        scene.server.finish_answer();
        scene.end().await;
        assert_eq!(handle.can_stop().await, Ok(true));

        scene.server.start_helper("ses_helper1", "ses_1");
        scene.server.start_helper("ses_helper2", "ses_helper1");
        scene.server.helper_says("ses_helper1", &["Done"]);
        scene.server.helper_says("ses_helper2", &["Done"]);
        scene.server.finish_helper("ses_helper1", "Done");
        assert_eq!(handle.can_stop().await, Ok(false));
        scene.server.finish_helper("ses_helper2", "Done");
        assert_eq!(handle.can_stop().await, Ok(true));

        for id in ["ses_1", "ses_helper2"] {
            scene.server.leave_waiting(Some(id));
            assert_eq!(handle.can_stop().await, Ok(false));
        }
        scene.server.leave_waiting(None);
        assert_eq!(handle.can_stop().await, Ok(true));
        scene.server.leave_running("sh_1");
        assert_eq!(handle.can_stop().await, Ok(false));
        handle.close().await;
        assert_eq!(handle.can_stop().await, Ok(false));
        assert!(handle.stays_after_end());
    }

    #[tokio::test]
    async fn a_command_in_the_background_can_be_stopped() {
        let mut scene = Scene::open(json!({})).await;
        scene.server.leave_running("sh_1");
        let shown = |what: &What| matches!(what, What::Background(Some(all)) if all.len() == 1);
        scene.until(shown).await;
        let handle = Arc::clone(&scene.opened.handle);
        let error = handle.stop_work("sh_2").await.unwrap_err().0;
        assert_eq!(error, "Background shell is no longer available");
        handle.stop_work("sh_1").await.unwrap();
        let gone = |what: &What| *what == What::Background(Some(vec![]));
        scene.until(gone).await;
    }

    #[tokio::test]
    async fn the_version_and_a_joined_service_are_told() {
        let scene = Scene::open(json!({})).await;
        let version = Some("2.6.7".into());
        let found = scene.opencode.inspect().await.unwrap();
        assert_eq!(found, Installation::Present { version });
        let server = StandIn::start().await;
        let launch = server.as_service();
        let scene = Scene::with(server, launch, json!({})).await;
        let report = scene.opencode.report().await.unwrap();
        assert!(
            report.starts_with("OpenCode server: http://127.0.0.1:"),
            "{report}"
        );
        assert_eq!(
            scene.opencode.inspect().await.unwrap(),
            Installation::Missing
        );
    }
}
