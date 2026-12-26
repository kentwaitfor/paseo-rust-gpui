//! Anthropic's Claude Code. The daemon starts the user's own `claude` program through Anthropic's
//! Agent SDK. `claude` keeps the sign-in, and this module never reads it. The conversations that
//! `claude` saved are only read to continue them here.

mod background;
mod changes;
mod commands;
mod conversation;
mod details;
mod going;
mod helper;
mod instructions;
mod models;
mod options;
mod own_tools;
mod partial_json;
mod replay;
mod requests;
mod rewind;
mod saved_subagents;
mod setup;
mod subagents;
mod tasks;
mod text;
mod tools;
mod transcripts;
mod usage;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

use futures_util::future::BoxFuture;
use paseo_core::agents::{
    About, Answer, Block, Capabilities, Catalog, Change, Command, Config, Earlier, Mode, Picture,
    Prompt, Session, Setting, written,
};
use paseo_core::program_updates::{self, Check};
use serde_json::{Map, Value, json};
use tokio::sync::{Mutex, MutexGuard, OwnedMutexGuard, mpsc};
use uuid::Uuid;

use self::changes::Effect;
use self::conversation::{Conversation, Start, written_by_user};
pub use self::helper::SharedHelper;
use self::helper::{Helper, Incoming, Unopened};
use self::instructions::Instructions;
use self::replay::Replayed;
use self::requests::Ask;
use self::setup::Version;
use super::installed::{self, Printed};
use super::program::{self, Launch};
use super::releases::Releases;
use super::updater;
use crate::adapters::starting::output_of;
use crate::providers::{
    Changed, Checker, Event, Extent, Handle, Installation, Levels, Opened, Opening, Pages, Past,
    Provider, ProviderError, Report, Rewound, Search, Stop, THINKING_LATER, Updater, What,
};

/// How long Claude Code has to stop something in the background.
const WORK_STOP_LIMIT: Duration = Duration::from_secs(15);
/// What Claude Code calls a task that was stopped, and did not end by itself.
const STOPPED: &str = "stopped";
pub const ID: &str = "claude";
const NAME: &str = "Claude Code";
const PAGES: Pages = Pages {
    install: "https://code.claude.com/docs/en/setup#install-claude-code",
    update: Some("https://code.claude.com/docs/en/setup#update-claude-code"),
};

const MISSING: &str = "Claude Code is not installed";

const CAPABILITIES: Capabilities = Capabilities {
    streaming: true,
    saved_sessions: true,
    session_list: true,
    changing_modes: true,
    mcp_servers: true,
    reasoning: true,
    tools: true,
    rewind_conversation: true,
    rewind_files: true,
    rewind_both: true,
    web_servers: None,
    added_instructions: Some(true),
};

pub struct Claude {
    /// The usual program is `claude`.
    pub launch: Launch,
    /// Tools that Claude must not use.
    pub disallowed_tools: Vec<String>,
    /// The user's own instructions for every agent. Empty if there are none.
    pub instructions: String,
    pub helper: SharedHelper,
}

impl Provider for Claude {
    fn gives_up_calls(&self) -> bool {
        true
    }

    fn about(&self) -> About {
        // These cloud services do not have the model that watches over the usual mode.
        let on = |name: &str| {
            let value = self.launch.variable(name).unwrap_or_default();
            let value = value.to_string_lossy().trim().to_lowercase();
            !["", "0", "false", "no", "off"].contains(&value.as_str())
        };
        let cloud = on("CLAUDE_CODE_USE_BEDROCK") || on("CLAUDE_CODE_USE_VERTEX");
        let mode = if cloud { setup::DEFAULT_MODE } else { "auto" };
        About {
            label: "Claude".into(),
            description: "Anthropic's multi-tool assistant with MCP support, streaming, and deep \
                          reasoning"
                .into(),
            docs: Some("https://paseo.sh/docs/supported-providers/claude-code".into()),
            default_mode: Some(mode.into()),
            ..About::default()
        }
    }

    fn catalog<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        Box::pin(async {
            let Some(installed) = Installed::find(&self.launch).await? else {
                return Ok(None);
            };
            let own = match setup::folder(&self.launch) {
                Some(folder) => models::own(&folder).await,
                None => vec![],
            };
            Ok(Some(Catalog {
                models: models::offered(installed.version, own),
                modes: setup::modes(),
            }))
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
        Box::pin(async {
            let mut report = installed::report(NAME, "claude", &self.launch).await;
            if self.launch.find().is_some() {
                // What Claude Code itself tells anybody who asks. It can name the account.
                let printed = installed::ask(&self.launch, &["auth", "status"]).await;
                let signed_in = match printed {
                    Ok(printed) => printed.joined(),
                    Err(failure) => failure.words(),
                };
                if !signed_in.is_empty() {
                    report.push_str(&format!("\n  Auth: {signed_in}"));
                }
            }
            Some(report)
        })
    }

    fn check(&self, options: &Map<String, Value>) -> Result<(), ProviderError> {
        options::check(options)
    }

    fn settings_before<'a>(
        &'a self,
        config: &'a Config,
    ) -> BoxFuture<'a, Result<Option<Vec<Setting>>, ProviderError>> {
        Box::pin(async move {
            let installed = Installed::find(&self.launch).await?;
            let version = installed.and_then(|installed| installed.version);
            let model = config.model.as_deref().unwrap_or_default().trim();
            Ok(Some(setup::settings(model, version)))
        })
    }

    fn takes_tool_servers(&self) -> bool {
        true
    }

    fn takes_instructions(&self) -> bool {
        true
    }

    fn is_there(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async { Ok(installed::is_there(&self.launch).await) })
    }

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        Box::pin(self.converse(opening))
    }

    fn thinking(&self, model: &str) -> Option<Levels> {
        models::thinking(model)
    }

    fn earlier(
        &self,
        search: Search,
    ) -> BoxFuture<'_, Result<Option<Vec<Earlier>>, ProviderError>> {
        Box::pin(in_files(&self.launch, move |config| {
            transcripts::list(config, &search).map(Some)
        }))
    }

    fn past<'a>(
        &'a self,
        session: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Past>, ProviderError>> {
        let (session, cwd) = (session.to_owned(), cwd.to_owned());
        Box::pin(in_files(&self.launch, move |config| {
            let read = || {
                let metadata = json!({ "provider": ID, "cwd": cwd });
                let metadata = metadata.as_object().cloned().unwrap_or_default();
                let Some(file) = transcripts::find(config, &cwd, &session)? else {
                    return Ok(Past {
                        metadata,
                        ..Past::default()
                    });
                };
                let Replayed {
                    rows, subagents, ..
                } = replay::read(&file, &cwd)?;
                Ok(Past {
                    metadata,
                    title: transcripts::given_name(&file)?,
                    rows,
                    subagents,
                    ..Past::default()
                })
            };
            read().map(Some).map_err(unreadable)
        }))
    }
}

#[expect(clippy::needless_pass_by_value, reason = "this is for `map_err`")]
fn unreadable(error: std::io::Error) -> ProviderError {
    ProviderError(format!("Cannot read the Claude session: {error}"))
}

struct Installed {
    program: PathBuf,
    /// Not known if Claude Code prints something new.
    version: Option<Version>,
}

impl Installed {
    /// `None` if Claude Code is not installed.
    async fn find(launch: &Launch) -> Result<Option<Self>, ProviderError> {
        // The SDK wants the whole path. Without one it starts a `claude` of its own.
        let Some(program) = launch.find() else {
            return Ok(None);
        };
        let printed = output_of(launch.command().arg("--version"));
        let printed = program::installed(NAME, printed.await)?;
        Ok(printed.map(|printed| Self {
            program,
            version: Version::of_claude_itself(&format!(
                "{}\n{}",
                String::from_utf8_lossy(&printed.stdout),
                String::from_utf8_lossy(&printed.stderr)
            )),
        }))
    }
}

impl Checker for Claude {
    fn check(&self, installed: Option<String>) -> BoxFuture<'_, Result<Check, ProviderError>> {
        Box::pin(async {
            let Some(installed) = installed else {
                let why = "The configured command does not report its version";
                return Ok(Check::Unknown(why.into()));
            };
            let Some(program) = updater::real_path(&self.launch).await else {
                return Ok(Check::Unknown(MISSING.into()));
            };
            let folder = setup::folder(&self.launch);
            let channel = setup::update_channel(folder.as_deref()).await;
            let latest = Releases::usual().claude(&program, channel).await?;
            Ok(program_updates::compare(Some(&installed), &latest))
        })
    }
}

impl Updater for Claude {
    fn update<'a>(
        &'a self,
        report: Report<'a>,
        stop: Stop,
    ) -> BoxFuture<'a, Result<program_updates::Outcome, ProviderError>> {
        Box::pin(async move {
            if self.launch.find().is_none() {
                return Ok(program_updates::Outcome::Failed(MISSING.into()));
            }
            let done = updater::updated_for_new_agents(NAME);
            let shown = self.launch.path();
            updater::run(&self.launch, &shown, "update", done, report, stop).await
        })
    }
}

impl Claude {
    async fn look(&self) -> Result<Installation, ProviderError> {
        if self.launch.find().is_none() {
            return Ok(Installation::Missing);
        }
        let printed = installed::ask(&self.launch, &["--version"]).await;
        let Printed { stdout, stderr } =
            printed.map_err(|failure| ProviderError(failure.message))?;
        let version = Version::of_claude_itself(&format!("{stdout}\n{stderr}"));
        let version = version.map(|version| version.to_string());
        Ok(Installation::Present { version })
    }

    async fn converse(&self, opening: Opening) -> Result<Opened, ProviderError> {
        let launch = self.launch.for_agent(&opening);
        let Opening {
            cwd,
            config,
            resume,
            passing,
            title,
            has_own_tools,
            ..
        } = opening;
        // A saved agent goes on in the mode that its user saw.
        let shown = resume.as_ref().and_then(|session| session.mode.clone());
        let mode = config.mode.clone().or(shown);
        let mode = mode.unwrap_or_else(|| setup::DEFAULT_MODE.into());
        setup::check_mode(&mode)?;
        let missing = || ProviderError(format!("{NAME} is not installed"));
        let installed = Installed::find(&self.launch).await?.ok_or_else(missing)?;
        let version = installed.version;

        let some = |choice: &Option<String>| {
            let choice = choice.as_deref().map(str::trim);
            choice
                .filter(|choice| !choice.is_empty())
                .map(str::to_owned)
        };
        let mut config = Config {
            model: some(&config.model),
            thinking: some(&config.thinking),
            ..config
        };
        let settled = changes::settle(&mut config);
        // Finds out early whether they fit.
        setup::options(&cwd, &config, version)?;

        let model_name = config.model.clone().unwrap_or_default();
        let mut session = Session {
            mode: Some(mode.clone()),
            modes: setup::modes().into_iter().map(plain).collect(),
            capabilities: CAPABILITIES,
            settings: setup::settings(&model_name, version),
            settled,
            usage_scope: Some(Uuid::new_v4().to_string()),
            model: config.model.clone(),
            thinking_left_out: true,
            ..Session::default()
        };
        let saved = resume.as_ref().map(|resume| resume.metadata.clone());
        let own = config.instructions.as_deref().unwrap_or_default();
        let instructions = [own, &self.instructions];
        let instructions = Instructions::new(instructions, &saved.unwrap_or_default());
        let earlier = resume.map(|resume| {
            session.id.clone_from(&resume.id);
            session.native_handle = resume.native_handle;
            session.metadata = resume.metadata;
            resume.id
        });
        let replayed = match earlier.clone() {
            Some(session) => {
                let cwd = cwd.clone();
                in_files(&launch, move |config| {
                    let file = transcripts::find(config, &cwd, &session);
                    let found = file.and_then(|file| match file {
                        Some(file) => replay::read(&file, &cwd).map(Some),
                        None => Ok(None),
                    });
                    found.map_err(unreadable)
                })
                .await?
            }
            None => None,
        };
        let mut metadata = Conversation::metadata(&cwd, &model_name, config.thinking.as_deref());
        if let Some(title) = title {
            metadata.insert("title".into(), title.into());
        }
        let conversation = Conversation::new(Start {
            earlier: replayed.unwrap_or_default(),
            metadata,
            cwd: cwd.clone(),
            mode,
            model: model_name.clone(),
            version,
            folder: setup::folder(&launch).unwrap_or_default(),
            instructions,
            session: earlier,
        });
        let (events, received) = mpsc::channel(256);
        let talk = Arc::new_cyclic(|own| Talk {
            own: own.clone(),
            cwd,
            passing,
            has_own_tools,
            launch,
            program: installed.program,
            version,
            disallowed_tools: self.disallowed_tools.clone(),
            shared: self.helper.clone(),
            state: Mutex::new(State {
                config,
                outdated: false,
                warned: false,
                conversation,
                helper: None,
                helpers: 0,
                stop_waits: false,
            }),
            lane: Arc::default(),
            events,
        });
        Ok(Opened {
            session,
            events: received,
            handle: talk,
        })
    }
}

/// Looks at what Claude Code saved, which can take a while.
async fn in_files<T: Send + 'static>(
    launch: &Launch,
    look: impl FnOnce(&Path) -> Result<Option<T>, ProviderError> + Send + 'static,
) -> Result<Option<T>, ProviderError> {
    let Some(config) = setup::folder(launch) else {
        return Ok(None);
    };
    let looked = tokio::task::spawn_blocking(move || look(&config)).await;
    looked.unwrap_or_else(|error| Err(ProviderError(error.to_string())))
}

/// An open conversation. Claude Code starts with the first message, and again with the next one
/// after it ended.
struct Talk {
    own: Weak<Talk>,
    cwd: String,
    /// Claude Code does not save the conversation.
    passing: bool,
    /// Whether the user has no tool server with the daemon's name, so that it is the daemon's.
    has_own_tools: bool,
    launch: Launch,
    /// The whole path of `claude`.
    program: PathBuf,
    version: Option<Version>,
    /// See [`Claude`].
    disallowed_tools: Vec<String>,
    shared: SharedHelper,
    /// Events are sent while this is locked, so that they keep their order.
    state: Mutex<State>,
    /// Held while a message goes to Claude or a turn is stopped, so that neither overtakes the
    /// other. Give it back only while the state is locked, after a look at `stop_waits`.
    lane: Arc<Mutex<()>>,
    events: mpsc::Sender<Event>,
}

struct State {
    conversation: Conversation,
    /// What Claude Code starts with. The conversation knows the mode.
    config: Config,
    /// The helper started with settings that no longer fit, so the next message needs a new one.
    outdated: bool,
    /// The user knows that Claude Code is too old for the agent's tool servers.
    warned: bool,
    helper: Option<Arc<Helper>>,
    /// How many there were, so that the last words of an earlier one are not taken for new.
    helpers: u64,
    /// A turn was stopped while its message was on the way. Whoever sends the message has to make
    /// Claude stop.
    stop_waits: bool,
}

/// Takes over what a helper says until it ends or nobody needs the conversation any more.
async fn listen(talk: Weak<Talk>, number: u64, mut incoming: mpsc::UnboundedReceiver<Incoming>) {
    while let Some(message) = incoming.recv().await {
        let Some(talk) = talk.upgrade() else {
            return;
        };
        let mut state = talk.state.lock().await;
        if state.helper.is_none() || state.helpers != number {
            return;
        }
        let mut reply = None;
        let mut over = false;
        let conversation = &mut state.conversation;
        let events = match message {
            Incoming::Message(message) => {
                let events = conversation.message(&message);
                over = conversation.is_missing();
                events
            }
            Incoming::Asked {
                id,
                tool,
                input,
                options,
            } => {
                let ask = Ask {
                    id: &id,
                    tool: &tool,
                    input: &input,
                    options: &options,
                };
                let (events, answer) = conversation.asked(ask);
                reply = answer.map(|answer| (id, answer));
                events
            }
            Incoming::Stops { timers } => {
                conversation.stops(timers);
                vec![]
            }
            Incoming::Thinks { helper, effort } => conversation.thinks(&helper, &effort),
            Incoming::Withdrawn(request) => conversation.withdrawn(&request).into_iter().collect(),
            Incoming::Finished { error, words } => {
                over = true;
                conversation.lost(error.as_deref(), &words)
            }
            Incoming::Ended(why) => {
                over = true;
                conversation.lost(Some(&why), "")
            }
        };
        talk.publish(events).await;
        let ended = if over {
            talk.drop_helper(&mut state).await
        } else {
            None
        };
        let helper = state.helper.clone();
        drop(state);
        if let (Some(helper), Some((request, answer))) = (helper, reply) {
            answer_soon(helper, request, answer);
        }
        if let Some(helper) = ended {
            helper.close().await;
            return;
        }
    }
}

/// Claude may have stopped waiting, which is no problem. The next message must not wait for this.
fn answer_soon(helper: Arc<Helper>, request: String, answer: Value) {
    tokio::spawn(async move {
        if let Err(error) = helper.reply(&request, answer).await {
            tracing::debug!(%error, "Claude did not wait for an answer");
        }
    });
}

impl Talk {
    /// Stops one thing in the background. Claude Code says apart from its answer how that ended.
    async fn end_work(&self, id: &str) -> Result<(), ProviderError> {
        let (helper, ended) = {
            let mut state = self.state.lock().await;
            let ended = state.conversation.stop_work(id)?;
            (state.helper.clone(), ended)
        };
        let helper = helper.ok_or_else(|| ProviderError("Claude ended".into()))?;
        let over = async {
            let mut ended =
                std::pin::pin!(async { ended.await.unwrap_or_else(|_| "connection lost".into()) });
            let mut asked = std::pin::pin!(helper.stop_task(WORK_STOP_LIMIT, id));
            tokio::select! {
                biased;
                how = &mut ended => {
                    if how == STOPPED {
                        asked.await?;
                    }
                    Ok::<_, ProviderError>(how)
                }
                answer = &mut asked => {
                    answer?;
                    Ok(ended.await)
                }
            }
        };
        let how = match tokio::time::timeout(WORK_STOP_LIMIT, over).await {
            Ok(how) => how?,
            Err(_) => "timeout".into(),
        };
        if how == STOPPED {
            Ok(())
        } else {
            Err(ProviderError(format!("Background work stop: {how}")))
        }
    }

    /// Call this only while the state is locked.
    async fn publish(&self, events: Vec<Event>) {
        for event in events {
            // Nobody listens any more if the agent closed.
            drop(self.events.send(event).await);
        }
    }

    /// Lets the next message start another one. The caller closes this one.
    async fn drop_helper(&self, state: &mut MutexGuard<'_, State>) -> Option<Arc<Helper>> {
        let events = state.conversation.restarts();
        self.publish(events).await;
        state.helper.take()
    }

    /// Ends a helper whose settings no longer fit.
    async fn renew(&self) {
        let ended = {
            let mut state = self.state.lock().await;
            if std::mem::take(&mut state.outdated) {
                self.drop_helper(&mut state).await
            } else {
                None
            }
        };
        if let Some(helper) = ended {
            helper.close().await;
        }
    }

    /// The helper for something other than a message. A running turn keeps its own.
    async fn helper_between_turns(&self) -> Result<Arc<Helper>, ProviderError> {
        if !self.state.lock().await.conversation.has_turn() {
            self.renew().await;
        }
        self.helper().await
    }

    /// Only called with the lane held.
    async fn helper(&self) -> Result<Arc<Helper>, ProviderError> {
        match self.start_helper().await {
            Ok(helper) => Ok(helper),
            Err(Unopened::Other(error)) => Err(error),
            Err(Unopened::Ended { error, words }) => {
                let state = self.state.lock().await;
                Err(ProviderError(state.conversation.explain(&error, &words)))
            }
        }
    }

    /// Only called with the lane held.
    async fn start_helper(&self) -> Result<Arc<Helper>, Unopened> {
        let (mut options, flags, warning);
        {
            let mut state = self.state.lock().await;
            if let Some(helper) = &state.helper {
                return Ok(Arc::clone(helper));
            }
            options = setup::options(&self.cwd, &state.config, self.version)?;
            let (prompt, events) = state.conversation.system_prompt();
            options["systemPrompt"] = prompt;
            self.publish(events).await;
            let skipped = own_tools::add(
                &mut options,
                &state.config,
                self.version,
                self.has_own_tools,
            );
            warning = skipped
                .filter(|_| !state.warned)
                .map(|skipped| skipped.to_string());
            flags = setup::flags(&state.config, self.version);
            options["pathToClaudeCodeExecutable"] = json!(self.program);
            if self.passing {
                options["persistSession"] = false.into();
                // The user's hooks are for their own conversations.
                options["settings"]["disableAllHooks"] = true.into();
            }
            if !self.disallowed_tools.is_empty() {
                let mut tools = options["disallowedTools"].as_array().cloned();
                let more = self.disallowed_tools.iter().map(|tool| json!(tool));
                tools.get_or_insert_default().extend(more);
                options["disallowedTools"] = json!(tools);
            }
            options["permissionMode"] = state.conversation.mode().into();
            if let Some(session) = state.conversation.session() {
                let name = if state.conversation.is_new() {
                    "sessionId"
                } else {
                    "resume"
                };
                options[name] = session.into();
            }
        }
        let opened = self.shared.open(&self.launch, &options, &flags).await;
        let (helper, incoming) = match opened {
            Ok(opened) => opened,
            Err(Unopened::Ended { error, words }) => {
                let mut state = self.state.lock().await;
                // Whoever sent a message fails the turn.
                if !state.conversation.has_turn() {
                    let events = state.conversation.lost(Some(&error), &words);
                    self.publish(events).await;
                }
                return Err(Unopened::Ended { error, words });
            }
            Err(other) => return Err(other),
        };
        let helper = Arc::new(helper);
        let mut state = self.state.lock().await;
        state.helpers += 1;
        state.helper = Some(Arc::clone(&helper));
        state.conversation.started();
        if let Some(warning) = warning {
            state.warned = true;
            self.publish(vec![state.conversation.warn(warning)]).await;
        }
        tokio::spawn(listen(self.own.clone(), state.helpers, incoming));
        Ok(helper)
    }

    async fn start(&self, turn: &str, prompt: &Prompt) -> Result<(), ProviderError> {
        let lane = Arc::clone(&self.lane).lock_owned().await;
        if let (Some(words), Some(talk)) = (rewind::typed(prompt), self.own.upgrade()) {
            talk.begin_rewind(turn, words, lane).await;
            return Ok(());
        }
        let id = Uuid::new_v4().to_string();
        {
            let mut state = self.state.lock().await;
            state.stop_waits = false;
            let events = state.conversation.begin(turn);
            state.conversation.asks(&id);
            self.publish(events).await;
        }
        let given = async {
            self.renew().await;
            let helper = match self.start_helper().await {
                Ok(helper) => helper,
                Err(Unopened::Other(error)) => return Err(error),
                Err(Unopened::Ended { error, words }) => {
                    // The user's message counts as sent, and its turn fails.
                    let mut state = self.state.lock().await;
                    if state.conversation.runs(turn) {
                        let events = state.conversation.lost(Some(&error), &words);
                        self.publish(events).await;
                    }
                    return Ok(());
                }
            };
            if !self.state.lock().await.conversation.sends(turn) {
                // It was stopped while Claude was starting.
                return Ok(());
            }
            let content = content(prompt);
            let text = written_by_user(&content);
            helper.prompt(&id, content, false).await?;
            self.name(turn, prompt, id, text).await;
            Ok(())
        };
        let given = given.await;
        let mut state = self.state.lock().await;
        if given.is_err() {
            state.conversation.abandon(turn);
        }
        self.sent(state, lane).await;
        given
    }

    /// Tells what Claude calls a message that it has now. It keeps none without words.
    async fn name(&self, turn: &str, prompt: &Prompt, name: String, text: Option<String>) {
        let Some(text) = text else {
            return;
        };
        let messages = prompt.ids.clone();
        let what = What::Named {
            messages,
            name,
            text,
        };
        let turn = turn.into();
        self.publish(vec![Event { turn, what }]).await;
    }

    /// Gives the lane back.
    async fn sent(&self, mut state: MutexGuard<'_, State>, lane: OwnedMutexGuard<()>) {
        if std::mem::take(&mut state.stop_waits) {
            drop(state);
            self.halt(lane).await;
        } else {
            drop(lane);
        }
    }

    /// Makes Claude stop. Its turn already counts as over.
    async fn halt(&self, _lane: OwnedMutexGuard<()>) {
        let (helper, unread) = {
            let mut state = self.state.lock().await;
            (state.helper.clone(), state.conversation.taken_back())
        };
        let Some(helper) = helper else {
            return;
        };
        if helper.interrupt(&unread).await {
            self.state.lock().await.conversation.forgot_messages();
            return;
        }
        // Claude would still begin a message that the user took back.
        let ended = {
            let mut state = self.state.lock().await;
            let same = state
                .helper
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &helper));
            if same {
                self.drop_helper(&mut state).await
            } else {
                None
            }
        };
        if let Some(helper) = ended {
            helper.close().await;
        }
    }

    async fn stop(&self, turn: &str) {
        let mut state = self.state.lock().await;
        let Some(events) = state.conversation.cancel(turn) else {
            return;
        };
        self.publish(events).await;
        let Ok(lane) = Arc::clone(&self.lane).try_lock_owned() else {
            state.stop_waits = true;
            return;
        };
        drop(state);
        if let Some(talk) = self.own.upgrade() {
            // The user need not wait for this, but the next message does.
            tokio::spawn(async move { talk.halt(lane).await });
        }
    }

    async fn add(&self, turn: &str, prompt: &Prompt) -> Result<bool, ProviderError> {
        if rewind::typed(prompt).is_some() {
            return Ok(false);
        }
        let lane = Arc::clone(&self.lane).lock_owned().await;
        let id = Uuid::new_v4().to_string();
        let (helper, replies) = {
            let mut state = self.state.lock().await;
            let helper = state.helper.clone();
            let Some(helper) = helper.filter(|_| state.conversation.runs(turn)) else {
                return Ok(false);
            };
            state.stop_waits = false;
            let (events, replies) = state.conversation.steer(id.clone());
            self.publish(events).await;
            (helper, replies)
        };
        // Claude must have the message before it hears that its requests were refused.
        let content = content(prompt);
        let text = written_by_user(&content);
        let sent = helper.prompt(&id, content, true).await;
        for (request, answer) in replies {
            answer_soon(Arc::clone(&helper), request, answer);
        }
        let mut state = self.state.lock().await;
        if sent.is_err() {
            state.conversation.not_sent(&id);
        } else {
            self.name(turn, prompt, id, text).await;
        }
        self.sent(state, lane).await;
        sent.map(|()| true)
    }

    async fn list_commands(&self) -> Result<Option<Vec<Command>>, ProviderError> {
        let lane = Arc::clone(&self.lane).lock_owned().await;
        let listed = async { self.helper_between_turns().await?.commands().await }.await;
        self.sent(self.state.lock().await, lane).await;
        Ok(Some(commands::commands(&listed?)))
    }

    async fn change_settings(&self, change: &Change) -> Result<Changed, ProviderError> {
        let lane = Arc::clone(&self.lane).lock_owned().await;
        let changed = self.pass_change_on(change).await;
        self.sent(self.state.lock().await, lane).await;
        changed
    }

    /// Only called with the lane held, so nothing else changes the settings meanwhile.
    async fn pass_change_on(&self, change: &Change) -> Result<Changed, ProviderError> {
        // Claude Code itself says whether it can have a mode or a model, so it has to run.
        match change {
            Change::Mode(mode) => {
                setup::check_mode(mode)?;
                let helper = self.helper_between_turns().await?;
                helper.set_mode(mode).await?;
            }
            Change::Model(model) => {
                let helper = self.helper_between_turns().await?;
                helper.set_model(model.as_deref()).await?;
            }
            Change::Thinking(_) | Change::Options(_) => {}
        }
        let (helper, mut config, outdated) = {
            let state = self.state.lock().await;
            let config = state.config.clone();
            (state.helper.clone(), config, state.outdated)
        };
        let Effect {
            flags,
            mut restart,
            besides,
        } = match change {
            Change::Mode(_) => Effect::default(),
            Change::Model(model) => changes::model(&mut config, model.as_deref(), self.version),
            Change::Thinking(level) => {
                changes::thinking(&mut config, level.as_deref(), self.version)?
            }
            Change::Options(new) => {
                changes::provider_options(&mut config, new, self.version, helper.is_some())?
            }
        };
        if let Some(helper) = helper.filter(|_| !flags.is_empty() && !outdated)
            && let Err(error) = helper.set_flags(flags).await
        {
            if matches!(change, Change::Options(_)) {
                return Err(error);
            }
            tracing::warn!(%error, "Claude has to start again for a new setting");
            restart = true;
        }
        let mut state = self.state.lock().await;
        state.outdated |= restart && state.helper.is_some();
        let settings = setup::settings(config.model.as_deref().unwrap_or_default(), self.version);
        state.config = config;
        for change in [change].into_iter().chain(&besides) {
            state.conversation.change(change);
        }
        let late = matches!(change, Change::Thinking(_)) && state.conversation.has_turn();
        Ok(Changed {
            besides,
            settings,
            facts: Map::new(),
            notice: late.then_some(THINKING_LATER),
        })
    }

    async fn pass_on(&self, request: &str, answer: &Answer) -> Result<(), ProviderError> {
        let (helper, mode) = {
            let state = self.state.lock().await;
            let mode = state.conversation.check(request, answer);
            let helper = state.helper.clone();
            let gone = || ProviderError("Claude is not running".into());
            (helper.ok_or_else(gone)?, mode.map_err(ProviderError)?)
        };
        if let Some(mode) = &mode {
            helper.set_mode(mode).await?;
        }
        let reply = {
            let mut state = self.state.lock().await;
            let answered = state.conversation.answer(request, answer);
            let (mut events, reply) = answered.map_err(ProviderError)?;
            if let Some(mode) = mode {
                events.splice(0..0, state.conversation.changed_mode(&mode));
            }
            self.publish(events).await;
            reply
        };
        helper.reply(request, reply).await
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
        Box::pin(self.add(turn, prompt))
    }

    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            self.stop(turn).await;
            Ok(())
        })
    }

    fn answer<'a>(
        &'a self,
        request: &'a str,
        answer: &'a Answer,
    ) -> BoxFuture<'a, Result<Option<Prompt>, ProviderError>> {
        Box::pin(async { self.pass_on(request, answer).await.map(|()| None) })
    }

    fn change<'a>(&'a self, change: &'a Change) -> BoxFuture<'a, Result<Changed, ProviderError>> {
        Box::pin(self.change_settings(change))
    }

    fn commands(&self) -> BoxFuture<'_, Result<Option<Vec<Command>>, ProviderError>> {
        Box::pin(self.list_commands())
    }

    fn rewind<'a>(
        &'a self,
        message: &'a str,
        extent: Extent,
    ) -> BoxFuture<'a, Result<Rewound, ProviderError>> {
        Box::pin(async move {
            let lane = Arc::clone(&self.lane).lock_owned().await;
            let done = self.go_back(message, extent).await;
            self.sent(self.state.lock().await, lane).await;
            done
        })
    }

    fn messages(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>> {
        Box::pin(self.saved_messages())
    }

    fn can_stop_work(&self) -> bool {
        true
    }

    fn stop_work<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(self.end_work(id))
    }

    fn can_stop(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async {
            let state = self.state.lock().await;
            // Otherwise something is on its way to Claude.
            let is_quiet = self.lane.try_lock().is_ok();
            Ok(is_quiet && state.conversation.can_stop())
        })
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            let helper = self.state.lock().await.helper.take();
            if let Some(helper) = helper {
                helper.close().await;
            }
        })
    }
}

/// A message as Claude reads it. Claude Code only runs a command that is the last part, so a typed
/// one goes behind what is attached to it.
fn content(prompt: &Prompt) -> Value {
    let (commands, others): (Vec<_>, Vec<_>) = prompt.blocks.iter().partition(|block| {
        let Block::Typed(text) = block else {
            return false;
        };
        let name = text.trim().strip_prefix('/');
        let name = name.and_then(|rest| {
            rest.split_whitespace()
                .next()
                .filter(|_| !rest.starts_with(char::is_whitespace))
        });
        name.is_some_and(|name| !name.contains('/'))
    });
    let parts = others.into_iter().chain(commands).filter_map(|block| {
        let text = match block {
            Block::Typed(text) => text.clone(),
            Block::Attached(attached) => written(attached),
            Block::Picture(Picture { mime, data, .. }) => {
                let known = ["image/jpeg", "image/png", "image/gif", "image/webp"];
                return known.contains(&&**mime).then(|| {
                    let source = json!({ "type": "base64", "media_type": mime, "data": &**data });
                    json!({ "type": "image", "source": source })
                });
            }
        };
        Some(json!({ "type": "text", "text": text }))
    });
    parts.collect()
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
