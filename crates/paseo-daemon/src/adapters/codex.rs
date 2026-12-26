//! OpenAI's Codex. The daemon starts the user's own `codex` program, which keeps the sign-in and
//! the conversations. This module never reads either.

mod asides;
mod background;
mod compactions;
mod conversation;
mod endpoint;
mod form;
mod history;
mod hooks;
mod instructions;
mod items;
mod options;
mod plans;
mod prompts;
mod questions;
mod requests;
mod rewind;
mod server;
mod setup;
mod skills;
mod subagents;
mod texts;
mod tool_servers;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::future::BoxFuture;
use paseo_core::agents::{
    About, Answer, Block, Capabilities, Catalog, Change, Command, Earlier, Mode, Outcome, Prompt,
    Request, Session, ToolPolicy, ToolServers, patch, written,
};
use paseo_core::names::by_language;
use paseo_core::program_updates::{self, Check};
use serde_json::{Map, Value, json};
use tokio::sync::{Mutex as AsyncMutex, mpsc};
use uuid::Uuid;

use self::asides::Aside;
use self::background::Background;
use self::conversation::{Conversation, Response};
pub use self::endpoint::Endpoint;
use self::history::{Told, Used};
use self::instructions::Instructions;
pub use self::options::rename_speed;
use self::plans::Plan;
use self::prompts::Typed;
use self::questions::{QUESTIONS, Questions, Resolution};
use self::server::{Incoming, Server, TURN_LIMIT};
use self::setup::{Defaults, Offer, Preset, Version, some_choice};
use self::skills::Skill;
use super::child::{Refusal, lock};
use super::installed;
use super::program::Launch;
use super::releases::Releases;
use super::updater;
use crate::adapters::starting::output_of;
use crate::providers::{
    Changed, Checker, Event, Extent, Handle, Installation, Opened, Opening, Pages, Past, Provider,
    ProviderError, Report, Rewound, Row, Search, Stop, THINKING_LATER, Updater, What,
};

pub const ID: &str = "codex";

/// How long Codex may take to list its models, as in Paseo.
const CATALOG_LIMIT: Duration = Duration::from_secs(120);
/// How long the end of one command may take after its turn was stopped.
const COMMAND_END_LIMIT: Duration = Duration::from_secs(2);
/// Codex's numbers for a request that makes no sense now, and one that it does not know.
const INVALID_REQUEST: i64 = -32600;
const UNKNOWN_METHOD: i64 = -32601;

const CAPABILITIES: Capabilities = Capabilities {
    streaming: true,
    saved_sessions: true,
    session_list: true,
    changing_modes: false,
    mcp_servers: true,
    reasoning: true,
    tools: true,
    rewind_conversation: true,
    rewind_files: false,
    rewind_both: false,
    web_servers: None,
    added_instructions: Some(true),
};

const PAGES: Pages = Pages {
    install: "https://developers.openai.com/codex/cli",
    update: Some("https://developers.openai.com/codex/cli"),
};

const MISSING: &str = "Codex is not installed";

pub struct Codex {
    /// The usual program is `codex`.
    pub launch: Launch,
    /// Where the models are, if not at OpenAI.
    pub endpoint: Option<Arc<Endpoint>>,
    /// The user's own instructions for every agent. Empty if there are none.
    pub instructions: String,
}

impl Provider for Codex {
    fn answered_in_vain(&self, request: &str) -> Result<(), ProviderError> {
        let error = format!("No pending Codex app-server permission request with id '{request}'");
        Err(ProviderError(error))
    }

    fn reopens_in_turn(&self) -> bool {
        true
    }

    fn about(&self) -> About {
        About {
            label: "Codex".into(),
            description: "OpenAI's Codex workspace agent with sandbox controls and optional \
                          network access"
                .into(),
            docs: Some("https://paseo.sh/docs/supported-providers/codex".into()),
            default_mode: Some("auto-review".into()),
            ..About::default()
        }
    }

    fn catalog<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        Box::pin(async {
            let listed = tokio::time::timeout(CATALOG_LIMIT, self.list()).await;
            listed.unwrap_or_else(|_| Err(Refusal::TimedOut.into()))
        })
    }

    fn offers_same_everywhere(&self) -> bool {
        true
    }

    fn pages(&self) -> Option<Pages> {
        Some(PAGES)
    }

    fn inspect(&self) -> BoxFuture<'_, Result<Installation, ProviderError>> {
        Box::pin(self.look())
    }

    fn checker(&self) -> Option<&dyn Checker> {
        Some(self)
    }

    fn updater(&self) -> Option<&dyn Updater> {
        Some(self)
    }

    fn report(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { Some(installed::report("Codex", "codex", &self.launch).await) })
    }

    fn check(&self, options: &Map<String, Value>) -> Result<(), ProviderError> {
        checked(options.clone()).map(drop)
    }

    fn is_there(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async { Ok(installed::is_there(&self.launch).await) })
    }

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        Box::pin(self.converse(opening))
    }

    fn asks_nobody(&self, options: &Map<String, Value>) -> bool {
        let is = |name: &str, value: &str| options.get(name).is_some_and(|is| is == value);
        is("approval_policy", "never") || is("sandbox_mode", "danger-full-access")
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
        Box::pin(async move {
            let Some((server, _)) = Server::start(&self.launch, &[]).await? else {
                return Ok(None);
            };
            let listed = history::list(&server, &search, self.endpoint.as_deref()).await;
            server.close().await;
            Ok(Some(listed?))
        })
    }

    fn past<'a>(
        &'a self,
        session: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Past>, ProviderError>> {
        Box::pin(async move {
            let Some((server, _)) = Server::start(&self.launch, &[]).await? else {
                return Err(missing());
            };
            let read = async {
                let mut params = json!({ "threadId": session, "cwd": cwd, "excludeTurns": true });
                if let Some(endpoint) = &self.endpoint {
                    let mut config = Map::new();
                    endpoint.add_to(&mut config);
                    params["config"] = config.into();
                    endpoint.resume(&server, session, &mut params).await?;
                }
                let used = Used::from(&resume(&server, session, params).await?);
                let chosen = Defaults {
                    model: some_choice(used.model.as_deref()),
                    effort: some_choice(used.thinking.as_deref()),
                };
                let models = setup::models(&server).await?;
                let chosen = chosen.filled(&server, &models).await;
                let told = history::read(&server, session, cwd).await?;
                let metadata = json!({ "provider": ID, "cwd": cwd });
                Ok(Some(Past {
                    title: used.name,
                    metadata: metadata.as_object().cloned().unwrap_or_default(),
                    model: chosen.model,
                    mode: None,
                    thinking: chosen.effort,
                    options: used.options,
                    rows: told.rows,
                    subagents: told.subagents,
                }))
            };
            let read = read.await;
            server.close().await;
            read
        })
    }

    fn replay<'a>(
        &'a self,
        session: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Past, ProviderError>> {
        Box::pin(async move {
            let Some((server, _)) = Server::start(&self.launch, &[]).await? else {
                return Err(missing());
            };
            let told = history::read(&server, session, cwd).await;
            server.close().await;
            let Told {
                rows, subagents, ..
            } = told?;
            Ok(Past {
                rows,
                subagents,
                ..Past::default()
            })
        })
    }

    fn put_away<'a>(
        &'a self,
        session: &'a Session,
        away: bool,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let Some((server, _)) = Server::start(&self.launch, &[]).await? else {
                return Ok(());
            };
            let done = archive(&server, &session.id, away).await;
            server.close().await;
            Ok(done?)
        })
    }
}

fn missing() -> ProviderError {
    ProviderError("Codex is not installed".into())
}

/// The options under their present names, if Codex has them all.
fn checked(mut options: Map<String, Value>) -> Result<Map<String, Value>, ProviderError> {
    options::rename_speed(&mut options)?;
    options::check(&options)?;
    Ok(options)
}

async fn archive(server: &Server, thread: &str, away: bool) -> Result<(), Refusal> {
    let method = if away {
        "thread/archive"
    } else {
        "thread/unarchive"
    };
    let about = json!({ "threadId": thread });
    match server.ask(method, about.clone()).await {
        // A thread that is not archived is fine, if Codex still has it.
        Err(Refusal::Refused { message, code })
            if !away && message.contains("no archived rollout found") =>
        {
            let there = server.ask("thread/read", about).await;
            there
                .map(drop)
                .map_err(|_| Refusal::Refused { message, code })
        }
        asked => asked.map(drop),
    }
}

/// An installed Codex. Its version is not known if it prints something new.
struct Installed {
    known: Option<Version>,
}

impl Checker for Codex {
    fn check(&self, installed: Option<String>) -> BoxFuture<'_, Result<Check, ProviderError>> {
        Box::pin(async move {
            let Some(program) = updater::real_path(&self.launch).await else {
                return Ok(Check::Unknown(MISSING.into()));
            };
            let latest = Releases::usual().codex(&program).await?;
            Ok(program_updates::compare(installed.as_deref(), &latest))
        })
    }
}

impl Updater for Codex {
    fn update<'a>(
        &'a self,
        report: Report<'a>,
        stop: Stop,
    ) -> BoxFuture<'a, Result<program_updates::Outcome, ProviderError>> {
        Box::pin(async move {
            let Some(program) = updater::real_path(&self.launch).await else {
                return Ok(program_updates::Outcome::Failed(MISSING.into()));
            };
            let mut launch = self.launch.clone();
            if let Some(home) = home_of(&program) {
                launch.environment.insert("CODEX_HOME".into(), home);
            }
            let shown = match launch.is_chosen {
                true => launch.name().to_owned(),
                false => launch.path(),
            };
            let done = updater::updated_for_new_agents("Codex");
            updater::run(&launch, &shown, "update", done, report, stop).await
        })
    }
}

/// The folder of Codex that a program of its own installer belongs to. Its updater finds itself only there, also if
/// the user keeps the account in another folder.
fn home_of(program: &Path) -> Option<String> {
    let program = program.to_str()?;
    let end = program.rfind("/packages/standalone/")?;
    (end > 0).then(|| program[..end].to_owned())
}

impl Codex {
    async fn look(&self) -> Result<Installation, ProviderError> {
        if self.launch.find().is_none() {
            return Ok(Installation::Missing);
        }
        let printed = installed::version(&self.launch).await;
        let printed = printed.map_err(|failure| ProviderError(failure.message))?;
        let line = printed.lines().next().unwrap_or_default().trim();
        let version = match line.split_once(char::is_whitespace) {
            Some((name, version)) if name.eq_ignore_ascii_case("codex-cli") => version.trim(),
            _ => line,
        };
        let version = Some(version.to_owned()).filter(|version| !version.is_empty());
        Ok(Installation::Present { version })
    }

    /// `None` if Codex is not installed.
    async fn version(&self) -> Result<Option<Installed>, ProviderError> {
        let printed = output_of(self.launch.command().arg("--version"));
        let printed = server::installed(printed.await)?;
        Ok(printed.map(|printed| {
            let known = Version::parse(&String::from_utf8_lossy(&printed.stdout));
            Installed { known }
        }))
    }

    /// `None` if Codex is not installed.
    async fn list(&self) -> Result<Option<Catalog>, ProviderError> {
        let Some(version) = self.version().await? else {
            return Ok(None);
        };
        let Some((server, _)) = Server::start(&self.launch, &[]).await? else {
            return Ok(None);
        };
        let models = setup::models(&server).await?;
        let defaults = setup::defaults(&server).await;
        server.close().await;
        Ok(Some(setup::catalog(&models, &defaults, version.known)))
    }

    async fn converse(&self, opening: Opening) -> Result<Opened, ProviderError> {
        let launch = self.launch.for_agent(&opening);
        let Opening {
            agent,
            cwd,
            config,
            resume,
            passing,
            title,
            waiting,
            ..
        } = opening;
        // A saved agent goes on in the mode that its user saw, chosen or not.
        let shown = resume.as_ref().and_then(|session| session.mode.clone());
        let mode = config.mode.or(shown);
        let preset = mode.as_deref().map(Preset::of).transpose()?;
        let options = checked(config.provider_options.unwrap_or_default())?;
        let version = self.version().await?.ok_or_else(missing)?.known;

        // The commands that Codex runs can find out which agent they belong to.
        let own_id = format!(
            "shell_environment_policy.set.PASEO_AGENT_ID={}",
            json!(agent)
        );
        let mut arguments = vec!["-c".into(), own_id];
        // Codex keeps goals with saved conversations only.
        let has_goals = asides::has_goals(version);
        if has_goals && !passing {
            arguments.extend(["--enable".into(), "goals".into()]);
        }
        let started = Server::start(&launch, &arguments).await?;
        let (server, incoming) = started.ok_or_else(missing)?;

        let models = setup::models(&server).await?;
        let styles = match server.ask("collaborationMode/list", json!({})).await {
            Ok(styles) => styles["data"].as_array().cloned().unwrap_or_default(),
            Err(error) => {
                tracing::debug!(%error, "this Codex has no planning mode");
                vec![]
            }
        };
        let chosen = Defaults {
            model: some_choice(config.model.as_deref()),
            effort: some_choice(config.thinking.as_deref()),
        };
        let Defaults { model, effort } = chosen.filled(&server, &models).await;
        let model = model.ok_or_else(|| ProviderError("Codex offers no models".into()))?;
        let offer = Offer {
            version,
            models,
            styles,
        };

        let plans = setup::plans(&options);
        let settled = offer.settle(Some(&model), &options);
        let mut options = options;
        options.extend(settled.clone());
        let turn = TurnSettings {
            model: Some(model.clone()),
            effort: effort.clone(),
            endpoint: self.endpoint.clone(),
            preset,
            options,
            tool_servers: config.tool_servers.unwrap_or_default(),
            tool_policy: config.tool_policy,
        };

        let own = config.instructions.unwrap_or_default();
        let instructions = Instructions::read([&own, &self.instructions], &server, &cwd).await;

        let thread = match &resume {
            Some(session) => session.id.clone(),
            None => new_thread(&server, &cwd, &turn, &instructions, passing).await?,
        };
        let earlier = resume.as_ref();
        let earlier = earlier.and_then(|session| session.metadata.get(QUESTIONS));
        let mut metadata = json!({
            "provider": ID,
            "cwd": cwd,
            "title": title,
            "threadId": thread,
            "model": model,
            "thinkingOptionId": effort,
            QUESTIONS: Questions::read(earlier).saved(),
        });
        if let Some(mode) = &mode {
            metadata["modeId"] = mode.as_str().into();
        }
        if let Some(policy) = &turn.tool_policy {
            metadata["toolPolicy"] = json!(policy);
        }
        if !own.is_empty() {
            metadata["systemPrompt"] = own.into();
        }
        instructions.note(&thread, &mut metadata);
        let metadata = metadata.as_object().cloned().unwrap_or_default();
        let mut session = Session {
            mode: Some(mode.unwrap_or_else(|| setup::DEFAULT_MODE.into())),
            modes: setup::modes(version).into_iter().map(plain).collect(),
            capabilities: CAPABILITIES,
            settings: offer.settings(Some(&model)),
            settled,
            facts: offer.facts(&turn.options),
            usage_scope: Some(Uuid::new_v4().to_string()),
            model: Some(model),
            thinking: effort,
            metadata_in_full: true,
            ..Session::default()
        };
        // Codex writes a conversation down with its first turn, so before that there is nothing
        // to go back to.
        let is_resumed = resume.is_some();
        let mut conversation =
            Conversation::new(thread.clone(), cwd.clone(), metadata, is_resumed, plans);
        conversation.keep_plan(waiting);
        if is_resumed {
            let saved = conversation.saved();
            session.id = saved.id;
            session.native_handle = saved.native_handle;
            session.metadata = saved.metadata;
        }

        let (sender, events) = mpsc::channel(256);
        let background = Background::new(thread.clone());
        let talk = Arc::new(Talk {
            conversation: Mutex::new(conversation),
            server,
            cwd,
            offer,
            has_goals,
            folder: prompts::folder(&launch),
            instructions,
            turn: Mutex::new(turn),
            events: sender.downgrade(),
            starting: AsyncMutex::default(),
            unwanted: Mutex::default(),
            ending: AsyncMutex::default(),
            unread: AsyncMutex::new(is_resumed),
            order: Mutex::default(),
            background,
        });
        if let Some(resumed) = resume {
            talk.load().await?;
            let Talk { server, .. } = &*talk;
            let instructions = &talk.instructions;
            instructions
                .renew(server, version, &thread, &resumed.metadata)
                .await?;
        }
        let changes = talk.background.changes();
        tokio::spawn(listen(Arc::downgrade(&talk), incoming, sender));
        tokio::spawn(background::watch(Arc::downgrade(&talk), changes));
        if is_resumed {
            talk.background.change();
        }
        Ok(Opened {
            session,
            events,
            handle: talk,
        })
    }
}

/// What the next turn of a conversation is started with.
#[derive(Clone)]
struct TurnSettings {
    /// `None` leaves these two to the user's own Codex settings.
    model: Option<String>,
    effort: Option<String>,
    endpoint: Option<Arc<Endpoint>>,
    /// `None` leaves the permissions to the user's own Codex settings.
    preset: Option<Preset>,
    options: Map<String, Value>,
    tool_servers: ToolServers,
    tool_policy: Option<ToolPolicy>,
}

impl TurnSettings {
    /// Adds the user's options for Codex and the agent's tool servers, if there are any.
    fn configure(&self, params: &mut Value) {
        let mut options = setup::for_codex(&self.options);
        if let Some(endpoint) = &self.endpoint {
            endpoint.add_to(&mut options);
        }
        tool_servers::add(&mut options, &self.tool_servers, self.tool_policy.as_ref());
        if !options.is_empty() {
            params["config"] = options.into();
        }
    }
}

/// Opens a saved thread, also if it is archived.
async fn resume(server: &Server, thread: &str, params: Value) -> Result<Value, ProviderError> {
    let resumed = server.ask("thread/resume", params.clone()).await;
    let archived = format!("session {thread} is archived.");
    let resumed = match resumed {
        Err(Refusal::Refused { message, .. }) if message.starts_with(&archived) => {
            let unarchive = json!({ "threadId": thread });
            server.ask("thread/unarchive", unarchive).await?;
            server.ask("thread/resume", params).await
        }
        other => other,
    };
    resumed.map_err(|error| {
        let error = ProviderError::from(error);
        ProviderError(format!("Failed to resume Codex thread {thread}: {error}"))
    })
}

async fn new_thread(
    server: &Server,
    cwd: &str,
    turn: &TurnSettings,
    instructions: &Instructions,
    passing: bool,
) -> Result<String, ProviderError> {
    let mut params = json!({ "model": turn.model, "cwd": cwd });
    if passing {
        // Codex does not save it.
        params["ephemeral"] = true.into();
    }
    if let Some(preset) = turn.preset {
        preset.for_thread(&mut params, &turn.options);
    }
    instructions.add_to(&mut params);
    turn.configure(&mut params);
    let started = server.ask("thread/start", params).await?;
    let id = started["thread"]["id"].as_str();
    id.map(str::to_owned)
        .ok_or_else(|| ProviderError("Codex did not name the new conversation".into()))
}

/// An open conversation.
struct Talk {
    server: Server,
    conversation: Mutex<Conversation>,
    cwd: String,
    offer: Offer,
    has_goals: bool,
    /// Where Codex keeps the user's prompts.
    folder: Option<PathBuf>,
    instructions: Instructions,
    turn: Mutex<TurnSettings>,
    /// Weak, so that the events end when the server does.
    events: mpsc::WeakSender<Event>,
    /// Held while Codex begins a turn. Only then the turn has a name with which it can be stopped.
    starting: AsyncMutex<()>,
    /// The turn that was stopped before Codex heard of it.
    unwanted: Mutex<Option<String>>,
    /// Held while a stopped turn's commands end. The next turn waits for it.
    ending: AsyncMutex<()>,
    /// The conversation is from before, and nobody looked yet at what is in it.
    unread: AsyncMutex<bool>,
    /// The next message, if it is about a plan that the user agreed to.
    order: Mutex<Option<String>>,
    background: Background,
}

/// Takes over what the server says until it ends or nobody needs the conversation any more.
async fn listen(
    talk: Weak<Talk>,
    mut incoming: mpsc::UnboundedReceiver<Incoming>,
    events: mpsc::Sender<Event>,
) {
    while let Some(message) = incoming.recv().await {
        let Some(talk) = talk.upgrade() else {
            return;
        };
        let happened = match message {
            Incoming::Notice { method, params } => {
                talk.background.notice(&method, &params);
                let (happened, late, stopped) = {
                    let mut conversation = lock(&talk.conversation);
                    let happened = conversation.notice(&method, &params);
                    let late = conversation.late_processes();
                    let is_end =
                        |event: &Event| matches!(event.what, What::Ended(Outcome::Canceled { .. }));
                    let stopped = happened.iter().any(is_end);
                    (happened, late, stopped)
                };
                if !late.is_empty() {
                    let _ending = talk.ending.lock().await;
                    talk.end_processes(late).await;
                } else if stopped {
                    // Whoever hears that the turn is over may count on its commands being over.
                    drop(talk.ending.lock().await);
                }
                happened
            }
            Incoming::Request { id, method, params } => {
                let asked = lock(&talk.conversation).request(id.clone(), &method, &params);
                let sent = match asked.1 {
                    Response::Later => Ok(()),
                    Response::Now(answer) => talk.server.answer(&id, answer),
                    Response::Refusal => talk.server.refuse(&id),
                };
                if let Err(error) = sent {
                    tracing::debug!(%error, "Codex did not wait for an answer");
                }
                asked.0
            }
            Incoming::Ended(why) => {
                tracing::info!(why, "Codex ended");
                lock(&talk.conversation).lost(&why)
            }
        };
        for event in happened {
            if events.send(event).await.is_err() {
                return;
            }
        }
    }
}

impl Talk {
    fn thread(&self) -> String {
        lock(&self.conversation).thread().to_owned()
    }

    async fn publish(&self, happened: Vec<Event>) {
        let Some(events) = self.events.upgrade() else {
            return;
        };
        for event in happened {
            if events.send(event).await.is_err() {
                return;
            }
        }
    }

    /// Makes sure that the server has the conversation in memory. It forgets one that nobody used
    /// for a while.
    async fn load(&self) -> Result<(), ProviderError> {
        let loaded = self.server.ask("thread/loaded/list", json!({})).await?;
        let mut loaded = loaded["data"].as_array().into_iter().flatten();
        let thread = self.thread();
        if loaded.any(|other| *other == *thread) {
            return Ok(());
        }
        let mut params = json!({ "threadId": thread, "cwd": self.cwd, "excludeTurns": true });
        self.instructions.add_to(&mut params);
        let endpoint = {
            let turn = lock(&self.turn);
            turn.configure(&mut params);
            turn.endpoint.clone()
        };
        if let Some(endpoint) = endpoint {
            endpoint.resume(&self.server, &thread, &mut params).await?;
        }
        resume(&self.server, &thread, params).await.map(drop)
    }

    /// Before the first new turn, this finds out what the user said before, and which helpers there
    /// are. Those outlive a daemon.
    /// Gives the rows of what it read.
    async fn look_back(&self) -> Result<Vec<Row>, ProviderError> {
        let mut unread = self.unread.lock().await;
        if *unread {
            let told = history::read(&self.server, &self.thread(), &self.cwd).await?;
            lock(&self.conversation).remember(told.messages, told.known);
            *unread = false;
            return Ok(told.rows);
        }
        Ok(vec![])
    }

    async fn start(&self, turn: &str, prompt: &Prompt) -> Result<(), ProviderError> {
        let _starting = self.starting.lock().await;
        // An interrupted turn's commands must be over first.
        drop(self.ending.lock().await);
        let dismissed = lock(&self.conversation).dismiss_plan("Dismissed by a new prompt");
        self.publish(dismissed).await;
        let order = lock(&self.order).take();
        let input = match order.is_some_and(|order| order == prompt.typed()) {
            // A name in the plan is not the user's wish for a skill.
            true => input(&prompt.blocks).collect(),
            false => self.input(prompt).await?,
        };
        self.load().await?;
        self.look_back().await?;
        let settings = lock(&self.turn).clone();
        let model = settings.model.as_deref();
        let mut params = json!({
            "threadId": self.thread(),
            "input": input,
            "serviceTier": self.offer.speed(model, &settings.options),
            "cwd": self.cwd,
        });
        if let Some(model) = model {
            params["model"] = model.into();
        }
        if let Some(effort) = &settings.effort {
            params["effort"] = effort.as_str().into();
        }
        if let Some(preset) = settings.preset {
            preset.for_turn(&mut params, &settings.options);
        }
        if let Some(style) = self.offer.style(&settings.options) {
            // This needs a model even when the user left it to Codex.
            let model = match &settings.model {
                Some(model) => Some(model.clone()),
                None => setup::defaults(&self.server).await.model,
            };
            let usual = || self.offer.model(None).map(|model| model.id.clone());
            params["collaborationMode"] = json!({
                "mode": style["mode"],
                "settings": {
                    "developer_instructions": null,
                    "model": model.or_else(usual),
                    "reasoning_effort": settings.effort,
                },
            });
        }
        settings.configure(&mut params);
        if let Some(form) = &prompt.form {
            params["outputSchema"] = form::strict(form)?;
        }
        if lock(&self.unwanted)
            .take()
            .is_some_and(|unwanted| unwanted == turn)
        {
            return Err(ProviderError("The turn was stopped before it began".into()));
        }
        lock(&self.conversation).begin(turn, prompt);
        let started = self.server.ask_within(TURN_LIMIT, "turn/start", params);
        let started = match started.await {
            Ok(started) => started,
            Err(error) => {
                lock(&self.conversation).abandon(turn);
                return Err(error.into());
            }
        };
        let native = started["turn"]["id"].as_str().unwrap_or_default();
        lock(&self.conversation).identify(turn, native);
        Ok(())
    }

    /// The skills that Codex has for the folder. `None` if it cannot list them.
    async fn skills(&self) -> Option<Vec<Skill>> {
        let listed = self
            .server
            .ask("skills/list", json!({ "cwds": [self.cwd] }))
            .await;
        match listed {
            Ok(listed) => Some(Skill::read(&listed)),
            Err(error) => {
                tracing::debug!(%error, "Codex did not list its skills");
                None
            }
        }
    }

    /// The skills that the user may have named in the text.
    async fn skills_for(&self, text: &str) -> Vec<Skill> {
        if !skills::may_name(text) {
            return vec![];
        }
        self.skills().await.unwrap_or_default()
    }

    /// The message as Codex wants it, with the text of the user's own prompt and with the skills.
    async fn input(&self, prompt: &Prompt) -> Result<Vec<Value>, ProviderError> {
        if let Some((template, arguments)) = self.own_prompt(prompt)? {
            let known = self.skills_for(arguments).await;
            let mut named = vec![];
            let arguments = skills::rewrite(arguments, &known, &mut named);
            let filled = prompts::fill(&template, &arguments);
            let parts = named.into_iter().map(Skill::part);
            return Ok(parts.chain([written_part(&filled)]).collect());
        }
        let known = self.skills_for(&prompt.typed()).await;
        let mut blocks = prompt.blocks.clone();
        let named = skills::name_in(&mut blocks, &known);
        let parts = named.into_iter().map(Skill::part);
        Ok(parts.chain(input(&blocks)).collect())
    }

    /// The text of the prompt that the message calls, and the arguments for it.
    fn own_prompt<'a>(
        &self,
        prompt: &'a Prompt,
    ) -> Result<Option<(String, &'a str)>, ProviderError> {
        let [Block::Typed(text)] = &prompt.blocks[..] else {
            return Ok(None);
        };
        let (Some(typed), Some(folder)) = (Typed::read(text), &self.folder) else {
            return Ok(None);
        };
        let found = prompts::find(folder, typed).transpose();
        let found = found.map_err(|error| ProviderError(error.to_string()))?;
        Ok(found.map(|template| (template, typed.arguments)))
    }

    /// Codex only looks for its commands and skills when a turn begins.
    async fn needs_a_turn(&self, prompt: &Prompt) -> Result<bool, ProviderError> {
        if self.own_prompt(prompt)?.is_some() {
            return Ok(true);
        }
        let known = self.skills_for(&prompt.typed()).await;
        Ok(!skills::name_in(&mut prompt.blocks.clone(), &known).is_empty())
    }

    async fn list_commands(&self) -> Vec<Command> {
        let mut commands = Aside::commands(self.has_goals);
        match self.skills().await {
            Some(skills) => commands.extend(skills.into_iter().map(Skill::command)),
            None => {
                let cwd = std::path::Path::new(&self.cwd);
                commands.extend(prompts::skills(self.folder.as_deref(), cwd));
            }
        }
        commands.extend(self.folder.iter().flat_map(|folder| prompts::list(folder)));
        commands.sort_by(|a, b| by_language(&a.name, &b.name));
        commands
    }

    /// Runs a command beside the turns. The answer is what the user reads about it.
    async fn run_aside(&self, aside: Aside) -> Option<String> {
        let (failure, ran) = match &aside {
            Aside::Compact => ("Failed to compact context", self.compact().await),
            Aside::Goal(goal) => ("Failed to update goal", self.set_goal(goal).await),
        };
        let text = match (ran, aside) {
            // Codex tells about it by itself.
            (Ok(()), Aside::Compact) => return None,
            (Ok(()), Aside::Goal(goal)) => goal.done(),
            (Err(error), _) => format!("{failure}: {error}"),
        };
        Some(asides::paragraph(&text))
    }

    async fn compact(&self) -> Result<(), ProviderError> {
        self.load().await?;
        lock(&self.conversation).compacts(true);
        let params = json!({ "threadId": self.thread() });
        let asked = self.server.ask("thread/compact/start", params).await;
        if asked.is_err() {
            lock(&self.conversation).compacts(false);
        }
        Ok(asked.map(drop)?)
    }

    async fn set_goal(&self, goal: &asides::Goal) -> Result<(), ProviderError> {
        let Some((method, params)) = goal.request(&self.thread()) else {
            return Ok(());
        };
        self.load().await?;
        // Codex works towards a goal in turns of its own.
        self.look_back().await?;
        Ok(self.server.ask(method, params).await.map(drop)?)
    }

    async fn halt(&self, turn: &str, native: &str) -> Result<(), ProviderError> {
        let _ending = self.ending.lock().await;
        let processes = lock(&self.conversation).processes(turn);
        let stop = |native: &str| {
            let params = json!({ "threadId": self.thread(), "turnId": native });
            self.server.ask("turn/interrupt", params)
        };
        let mut stopped = stop(native).await;
        if let Some(actual) = stopped.as_ref().err().and_then(other_turn) {
            stopped = stop(&actual).await;
        }
        match stopped {
            Ok(_) => {}
            Err(Refusal::Refused { message, .. }) if message == "no active turn to interrupt" => {}
            // The turn ended with the program.
            Err(Refusal::Ended | Refusal::Lost(_)) => return Ok(()),
            Err(error) => return Err(error.into()),
        }
        self.end_processes(processes).await;
        Ok(())
    }

    /// Ends commands that Codex left running. Only called with `ending` held.
    async fn end_processes(&self, processes: Vec<String>) {
        for process in processes {
            let params = json!({ "threadId": self.thread(), "processId": process });
            let method = "thread/backgroundTerminals/terminate";
            let ended = self.server.ask_within(COMMAND_END_LIMIT, method, params);
            if let Err(error) = ended.await {
                tracing::warn!(%error, process, "a stopped turn's command may still run");
            }
        }
    }

    /// Everything here counts from the next turn.
    fn change_settings(&self, change: &Change) -> Result<Changed, ProviderError> {
        let mut current = lock(&self.turn);
        let mut settings = current.clone();
        let mut conversation = lock(&self.conversation);
        let running = conversation.has_turn();
        let mut notice = None;
        let mut besides = None;
        match change {
            Change::Mode(mode) => {
                settings.preset = Some(Preset::of(mode)?);
                notice = running.then_some("Permission mode applies next turn");
            }
            Change::Model(model) => {
                settings.model.clone_from(model);
                besides = self.offer.lost_speed(model.as_deref(), &settings.options);
                if let Some(Change::Options(new)) = &besides {
                    patch(&mut settings.options, new);
                }
            }
            Change::Thinking(effort) => {
                settings.effort = some_choice(effort.as_deref());
                besides = Some(Change::Thinking(settings.effort.clone()));
                notice = running.then_some(THINKING_LATER);
            }
            Change::Options(new) => {
                let options = &mut settings.options;
                let model = settings.model.as_deref();
                besides = self.offer.change_options(model, options, new)?;
            }
        }
        let plans = setup::plans(&settings.options);
        for change in [change].into_iter().chain(&besides) {
            conversation.change(change, plans);
        }
        let changed = Changed {
            besides: besides.into_iter().collect(),
            settings: self.offer.settings(settings.model.as_deref()),
            facts: self.offer.facts(&settings.options),
            notice,
        };
        *current = settings;
        Ok(changed)
    }

    /// Adds a message to the turn that runs. `false` if Codex did not take it. For `is_hidden`, see
    /// [`Conversation::add`].
    async fn join(
        &self,
        native: &str,
        prompt: &Prompt,
        is_hidden: bool,
    ) -> Result<bool, ProviderError> {
        let input: Value = input(&prompt.blocks).collect();
        lock(&self.conversation).add(prompt, subagents::words(&input), is_hidden);
        let mut params = json!({
            "threadId": self.thread(),
            "expectedTurnId": native,
            "input": input,
        });
        if let [.., id] = &prompt.ids[..] {
            params["clientUserMessageId"] = id.as_str().into();
        }
        let steered = self.server.ask_within(TURN_LIMIT, "turn/steer", params);
        let Err(refusal) = steered.await else {
            return Ok(true);
        };
        lock(&self.conversation).not_added(prompt);
        match not_taken(&refusal) {
            true => Ok(false),
            false => Err(refusal.into()),
        }
    }

    /// The answers to questions that Codex did not wait for. They join the turn that runs, or begin
    /// a new one.
    async fn settle_question(
        &self,
        request: &str,
        answer: &Answer,
        (resolution, text): (Resolution, Option<String>),
    ) -> Result<Option<Prompt>, ProviderError> {
        let running = lock(&self.conversation).running();
        let mut order = text.map(|text| Prompt::from(&*text));
        if let (Some(answers), Some((_, native))) = (&mut order, &running) {
            answers.ids = vec![Uuid::new_v4().to_string()];
            let joined = match native {
                Some(native) => self.join(native, answers, true).await?,
                None => false,
            };
            if !joined {
                let why = "The active Codex turn changed. Retry sending your answer.";
                return Err(ProviderError(why.into()));
            }
            order = None;
        }
        let turn = running.map(|(turn, _)| turn).unwrap_or_default();
        let settled =
            lock(&self.conversation).settle_question(request, resolution, answer.clone(), &turn);
        self.publish(settled).await;
        if let Some(order) = &order {
            *lock(&self.order) = Some(order.typed());
        }
        Ok(order)
    }

    async fn pass_on(
        &self,
        request: &str,
        answer: &Answer,
    ) -> Result<Option<Prompt>, ProviderError> {
        let plan = lock(&self.conversation).take_plan(request);
        if let Some(plan) = plan {
            return self.settle_plan(plan, answer).await;
        }
        let resolved = lock(&self.conversation).resolve_question(request, answer);
        if let Some(resolved) = resolved {
            return self.settle_question(request, answer, resolved?).await;
        }
        let answered = lock(&self.conversation).answer(request, answer);
        let Some((events, id, reply)) = answered else {
            return Err(ProviderError(format!("No pending request {request}")));
        };
        self.publish(events).await;
        self.server.answer(&id, reply)?;
        Ok(None)
    }

    /// If the user agrees to the plan, planning is over and Codex gets a turn for the work.
    async fn settle_plan(
        &self,
        plan: Plan,
        answer: &Answer,
    ) -> Result<Option<Prompt>, ProviderError> {
        let mut happened = vec![];
        let mut order = None;
        if matches!(answer, Answer::Allow { .. }) {
            let off = Map::from_iter([(setup::PLAN.to_owned(), false.into())]);
            let changed = self.change_settings(&Change::Options(off.clone()))?;
            let facts = changed.facts.into_iter();
            let facts = facts.map(|(name, value)| What::Fact { name, value });
            let whats = [What::Options(off)].into_iter().chain(facts);
            let turn = String::new();
            happened.extend(whats.map(|what| Event {
                turn: turn.clone(),
                what,
            }));
            let text = plan.order();
            *lock(&self.order) = Some(text.clone());
            order = Some(text.as_str().into());
        }
        happened.extend(plan.answered(answer.clone(), ""));
        self.publish(happened).await;
        Ok(order)
    }
}

impl Handle for Talk {
    fn prompt<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(self.start(turn, prompt))
    }

    fn can_steer(&self) -> bool {
        true
    }

    fn steer<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<bool, ProviderError>> {
        Box::pin(async move {
            let Some(native) = lock(&self.conversation).native_turn(turn) else {
                return Ok(false);
            };
            if self.needs_a_turn(prompt).await? {
                return Ok(false);
            }
            if lock(&self.conversation).native_turn(turn).as_ref() != Some(&native) {
                return Ok(false);
            }
            if !self.join(&native, prompt, false).await? {
                return Ok(false);
            }
            // The message counts as the answer to whatever the agent waits for.
            let waiting = lock(&self.conversation).waiting();
            for request in waiting {
                let why = "The user answered with a message instead of approving. Their message \
                           follows.";
                self.pass_on(&request, &Answer::too_late(why)).await?;
            }
            Ok(true)
        })
    }

    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let named = || {
                let mut conversation = lock(&self.conversation);
                conversation.stopping(turn, true);
                conversation.native_turn(turn)
            };
            let mut native = named();
            if native.is_none() {
                *lock(&self.unwanted) = Some(turn.into());
                drop(self.starting.lock().await);
                native = named();
            }
            match native {
                Some(native) => {
                    let halted = self.halt(turn, &native).await;
                    if halted.is_err() {
                        lock(&self.conversation).stopping(turn, false);
                    }
                    halted
                }
                // It is over, or it never began.
                None => Ok(()),
            }
        })
    }

    fn end_program<'a>(&'a self, turn: &'a str) -> Option<BoxFuture<'a, ()>> {
        Some(Box::pin(async move {
            tracing::warn!(turn, "the user stops a Codex that does not react");
            lock(&self.conversation).stopping(turn, true);
            self.server.close().await;
        }))
    }

    fn answer<'a>(
        &'a self,
        request: &'a str,
        answer: &'a Answer,
    ) -> BoxFuture<'a, Result<Option<Prompt>, ProviderError>> {
        Box::pin(self.pass_on(request, answer))
    }

    fn change<'a>(&'a self, change: &'a Change) -> BoxFuture<'a, Result<Changed, ProviderError>> {
        Box::pin(async move { self.change_settings(change) })
    }

    fn commands(&self) -> BoxFuture<'_, Result<Option<Vec<Command>>, ProviderError>> {
        Box::pin(async { Ok(Some(self.list_commands().await)) })
    }

    fn aside<'a>(&'a self, text: &'a str) -> Option<BoxFuture<'a, Option<String>>> {
        let aside = Aside::read(text, self.has_goals)?;
        Some(Box::pin(self.run_aside(aside)))
    }

    fn rewind<'a>(
        &'a self,
        message: &'a str,
        extent: Extent,
    ) -> BoxFuture<'a, Result<Rewound, ProviderError>> {
        Box::pin(self.go_back(message, extent))
    }

    fn messages(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>> {
        Box::pin(async {
            self.look_back().await?;
            Ok(lock(&self.conversation).messages().names())
        })
    }

    fn can_stop_work(&self) -> bool {
        true
    }

    fn stop_work<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(self.background.stop(&self.server, id))
    }

    fn waiting(&self) -> Vec<Request> {
        lock(&self.conversation).open_requests()
    }

    fn can_stop(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async {
            if self.server.has_ended() {
                return Ok(true);
            }
            let is_used = || {
                let conversation = lock(&self.conversation);
                conversation.has_turn() || conversation.is_waiting()
            };
            if is_used() || self.server.is_asked() {
                return Ok(false);
            }
            let rests = background::rests(&self.server, &self.thread()).await?;
            Ok(rests && !is_used() && !self.server.is_asked())
        })
    }

    fn is_over(&self) -> bool {
        self.server.has_ended()
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.server.close())
    }
}

/// Paseo shows the looks of a mode only where a new agent is set up.
fn plain(mode: Mode) -> Mode {
    Mode {
        icon: None,
        color_tier: None,
        permission_tier: None,
        unattended: None,
        ..mode
    }
}

fn written_part(text: &str) -> Value {
    json!({ "type": "text", "text": text, "text_elements": [] })
}

fn input(blocks: &[Block]) -> impl Iterator<Item = Value> {
    let mut after_text = false;
    blocks.iter().map(move |block| {
        let text = match block {
            Block::Picture(picture) => {
                after_text = false;
                return json!({ "type": "localImage", "path": picture.path });
            }
            Block::Typed(text) => text.clone(),
            // Paseo takes attached text for typed text, and does not set it apart.
            Block::Attached(attached) if attached["type"] == "text" => written(attached),
            Block::Attached(attached) if after_text => format!("\n\n{}", written(attached)),
            Block::Attached(attached) => written(attached),
        };
        after_text = !text.is_empty();
        written_part(&text)
    })
}

/// The turn that runs instead of the one that the request named.
fn other_turn(refusal: &Refusal) -> Option<String> {
    let Refusal::Refused {
        code: INVALID_REQUEST,
        message,
    } = refusal
    else {
        return None;
    };
    let rest = message.strip_prefix("expected active turn id ")?;
    let (_, found) = rest.split_once(" but found ")?;
    let found = found.trim().trim_matches('`');
    (!found.is_empty()).then(|| found.to_owned())
}

/// Whether Codex surely did not take the message. After any other error it may have.
fn not_taken(refusal: &Refusal) -> bool {
    match refusal {
        Refusal::Refused {
            code: UNKNOWN_METHOD,
            ..
        } => true,
        Refusal::Refused {
            code: INVALID_REQUEST,
            message,
        } => {
            message == "no active turn to steer"
                || message == "active turn uses a different output schema"
                || other_turn(refusal).is_some()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_attached_text_follows_the_words_directly() {
        let text = |text: &str| json!({ "type": "text", "text": text });
        let issue = json!({
            "type": "forge_issue", "forge": "github", "number": 1, "title": "Broken", "url": "u",
        });
        let prompt = Prompt::new("Look", vec![], vec![text("here"), issue]);
        let parts: Vec<_> = input(&prompt.blocks).collect();
        let texts: Vec<_> = (0..3).filter_map(|at| parts[at]["text"].as_str()).collect();
        assert_eq!(texts[..2], ["Look", "here"]);
        assert!(texts[2].starts_with("\n\n"), "{texts:?}");
    }

    #[test]
    fn only_a_clear_refusal_means_that_a_message_was_not_taken() {
        let refused = |code, message: &str| Refusal::Refused {
            code,
            message: message.into(),
        };
        let other = refused(INVALID_REQUEST, "expected active turn id `a` but found `b`");
        assert_eq!(other_turn(&other).as_deref(), Some("b"));
        assert!(not_taken(&other));
        assert!(not_taken(&refused(
            INVALID_REQUEST,
            "no active turn to steer"
        )));
        assert!(not_taken(&refused(UNKNOWN_METHOD, "?")));
        assert!(!not_taken(&refused(INVALID_REQUEST, "bad input")));
        assert!(!not_taken(&Refusal::TimedOut));
    }
}
