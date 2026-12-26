//! Google's Antigravity, whose program `agy` speaks the Agent Client Protocol. Its habits differ
//! from what [`acp`](super::acp) expects of the user's own programs: it does without the daemon's
//! files and commands, and a turn can go on after the program said that it is over.

mod conversation;
mod setup;
mod subagents;
mod talk;
mod tools;
mod transcript;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use paseo_core::agents::{About, Capabilities, Catalog, Earlier, Session};
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;

use self::conversation::Conversation;
use self::subagents::Subagents;
use self::talk::{Start, Talk};
use super::acp::server::{Errors, Incoming, Refused, Server};
use super::acp::{Can, servers};
use super::child::Refusal;
use super::installed::Report;
use super::program::{End, How, Launch};
use crate::providers::{
    Installation, Opened, Opening, Pages, Past, Provider, ProviderError, Row, Search, What,
};

pub const ID: &str = "antigravity";
/// The program and what makes it speak the protocol.
pub const PROGRAM: [&str; 2] = ["agy", "acp"];

/// The saved setting of [`acp`](super::acp) that accepts every request.
const ACCEPTS_ALL: &str = "auto_accept";

/// How long the program may take to introduce itself.
const START_LIMIT: Duration = Duration::from_secs(10);
/// How long the program may take to close a conversation.
const CLOSE_LIMIT: Duration = Duration::from_secs(1);
/// How long to wait for more of an earlier conversation, if the program does not say when it is
/// complete.
const REPEAT_PAUSE: Duration = Duration::from_millis(200);
/// How long to look for more conversations when there are enough already. The program does not have
/// to list the newest ones first.
const SEARCH_LIMIT: Duration = Duration::from_secs(2);

const CAPABILITIES: Capabilities = Capabilities {
    streaming: true,
    saved_sessions: true,
    session_list: true,
    changing_modes: true,
    mcp_servers: true,
    reasoning: true,
    tools: true,
    rewind_conversation: false,
    rewind_files: false,
    rewind_both: false,
    web_servers: None,
    added_instructions: Some(true),
};

pub struct Antigravity {
    launch: Launch,
    /// The user chose no program in the settings.
    is_usual: bool,
    /// The user's own instructions for every agent. Empty if there are none.
    instructions: String,
}

/// A running program that is only asked something.
struct Asked {
    server: Server,
    incoming: mpsc::UnboundedReceiver<Incoming>,
    about: Value,
    conversation: Conversation,
}

impl Antigravity {
    pub fn new(
        command: Option<Vec<String>>,
        environment: std::collections::BTreeMap<String, String>,
        instructions: &str,
    ) -> Self {
        let is_usual = command.is_none();
        let command = command.unwrap_or_else(|| PROGRAM.map(Into::into).to_vec());
        Self {
            launch: Launch::new(PROGRAM[0], Some(command), environment),
            is_usual,
            instructions: instructions.into(),
        }
    }

    fn installed(&self) -> Option<Launch> {
        setup::find(&self.launch, self.is_usual)
    }

    async fn described(&self) -> String {
        let mut report = Report::new(&self.about().label);
        // The usual program is looked for by its name, also if it is found somewhere else.
        let configured = Launch {
            is_chosen: !self.is_usual,
            ..self.launch.clone()
        };
        let name = Some(configured.name()).filter(|name| !name.contains('/'));
        report.search(&configured, name).await;
        let Some(launch) = self.installed() else {
            report.place(&configured);
            let name = configured.name();
            report.row("Error", &format!("{name} not found on PATH"));
            return report.text();
        };
        report.place(&launch);
        let version = match setup::said(&launch).await {
            Ok(version) => version.unwrap_or_else(|| "unknown".into()),
            Err(failure) => format!("error: {}", failure.message),
        };
        report.row("Version", &version);
        let sign_in = setup::sign_in(&launch);
        match setup::check_version(&launch).await {
            Ok(()) => sign_in.iter().for_each(|line| report.line(line)),
            Err(error) => report.row("Error", &format!("{error}\n{}", sign_in.join("\n"))),
        }
        report.text()
    }

    /// Like [`Self::installed`], if there has to be one.
    fn needed(&self) -> Result<Launch, ProviderError> {
        let missing = || ProviderError(format!("Provider '{ID}' is not available"));
        self.installed().ok_or_else(missing)
    }

    async fn list(&self, cwd: &str) -> Result<Option<Catalog>, ProviderError> {
        let Some(launch) = self.installed() else {
            return Ok(None);
        };
        setup::check_version(&launch).await?;
        // The answer counts for all folders, so one that is gone must not spoil it.
        let home = launch.variable("HOME").unwrap_or_default();
        let home = home.to_string_lossy();
        let is_there = tokio::fs::metadata(cwd)
            .await
            .is_ok_and(|about| about.is_dir());
        let cwd = if is_there { cwd } else { &*home };
        let mut asked = Asked::start(&launch, cwd).await?;
        let catalog = asked.catalog(cwd).await;
        asked.close().await;
        catalog.map(Some)
    }

    async fn search(&self, search: Search) -> Result<Option<Vec<Earlier>>, ProviderError> {
        let Some(launch) = self.installed() else {
            return Ok(None);
        };
        let home = launch.variable("HOME").unwrap_or_default();
        let folder = match &search.cwd {
            Some(cwd) => cwd.clone(),
            None => home.to_string_lossy().into_owned(),
        };
        let mut asked = Asked::start(&launch, &folder).await?;
        let has_list = &asked.about["agentCapabilities"]["sessionCapabilities"]["list"];
        let found = match has_list.is_null() {
            true => Ok(None),
            false => asked.search(&search).await.map(Some),
        };
        asked.server.close().await;
        found
    }

    async fn read(&self, session: &str, cwd: &str) -> Result<Option<Past>, ProviderError> {
        let launch = self.needed()?;
        let native = native(session).ok_or_else(|| unknown(session))?;
        let mut asked = Asked::start(&launch, cwd).await?;
        let read = asked.read(&native, cwd).await.map(|mut past| {
            let tools = asked.conversation.tools();
            let subagents = transcript::folder(&launch)
                .and_then(|folder| Subagents::new(folder, &native, cwd, tools, Instant::now()));
            for what in subagents.into_iter().flat_map(|mut found| found.take()) {
                match what {
                    What::Item(item) => past.rows.push(Row { item, at: None }),
                    What::Subagent(change) => past.subagents.push(change),
                    _ => {}
                }
            }
            past
        });
        asked.server.close().await;
        read.map(Some)
    }

    async fn converse(&self, opening: Opening) -> Result<Opened, ProviderError> {
        let launch = self.needed()?.for_agent(&opening);
        let Opening {
            cwd,
            config,
            resume,
            ..
        } = opening;
        let earlier = match &resume {
            Some(session) => Some(native(&session.id).ok_or_else(|| unknown(&session.id))?),
            None => None,
        };
        let tool_servers = config.tool_servers.unwrap_or_default();
        let started = Server::start(&launch, Some(&cwd), can(), Errors::AsTold);
        let (server, incoming, about) = in_time(started).await?;

        let mut params =
            json!({ "cwd": cwd, "mcpServers": servers(&tool_servers, Can::default()) });
        let own = config.instructions.unwrap_or_default();
        let instructions = [&*own, &self.instructions].map(str::trim);
        let instructions: Vec<_> = instructions.into_iter().filter(|t| !t.is_empty()).collect();
        let can = &about["agentCapabilities"]["_meta"][ID]["systemPrompt"]["append"];
        if !instructions.is_empty() && *can == true {
            let text = instructions.join("\n\n");
            params["_meta"] = json!({ ID: { "systemPrompt": { "append": text } } });
        }
        let start = Start {
            server,
            repeats_first: setup::repeats_first(&about["agentInfo"]),
            conversation: Conversation::new(tool_servers.keys().cloned().collect()),
        };
        let (talk, events) = Talk::new(start, incoming);
        let opened = async {
            talk.open(params, earlier.as_deref()).await?;
            if let Some(folder) = transcript::folder(&launch) {
                talk.follow(folder, cwd.clone()).await;
            }
            let modes = talk.look(Conversation::state).modes;
            if let Some(mode) = config.mode.as_deref().filter(|_| resume.is_none())
                && !modes.iter().any(|known| known.id == mode)
            {
                let known: Vec<_> = modes.iter().map(|mode| &*mode.id).collect();
                return Err(ProviderError(format!(
                    "Invalid mode '{mode}' for provider '{ID}'. Available modes: {}",
                    known.join(", ")
                )));
            }
            let mut options = config.provider_options.unwrap_or_default();
            // An agent that once ran as the user's own program saved this instead of a mode. It
            // stays saved, so it counts only until the agent has a mode of this provider.
            let allowed_all = options.remove(ACCEPTS_ALL) == Some(true.into());
            let is_known = |mode: &String| modes.iter().any(|known| known.id == *mode);
            let mode = config.mode.filter(|mode| !mode.is_empty());
            let mode = mode.filter(|mode| !allowed_all || is_known(mode));
            let wanted = talk::Wanted {
                model: config.model.filter(|model| !model.is_empty()),
                mode: Some(mode.unwrap_or_else(|| setup::FULL_ACCESS.into())),
                thinking: config.thinking.filter(|level| !level.is_empty()),
                options,
            };
            talk.configure(wanted).await?;
            talk.tell_state().await;
            talk.wait_for_commands().await;
            Ok(())
        };
        if let Err(error) = opened.await {
            crate::providers::Handle::close(&*talk).await;
            return Err(error);
        }
        let (native, state) =
            talk.look(|conversation| (conversation.session().to_owned(), conversation.state()));
        let mut metadata = saved(&native);
        metadata.insert("cwd".into(), cwd.into());
        let session = Session {
            id: handle(&native),
            model: state.model,
            mode: state.mode,
            thinking: state.thinking,
            modes: state.modes,
            capabilities: CAPABILITIES,
            settings: state.settings,
            metadata,
            metadata_fixed: true,
            ..Session::default()
        };
        Ok(Opened {
            session,
            events,
            handle: talk,
        })
    }
}

impl Asked {
    async fn start(launch: &Launch, cwd: &str) -> Result<Self, ProviderError> {
        let started = Server::start(launch, Some(cwd), can(), Errors::AsTold);
        let (server, incoming, about) = in_time(started).await?;
        Ok(Self {
            server,
            incoming,
            about,
            conversation: Conversation::default(),
        })
    }

    /// Sends a request and takes in what the program says before its answer.
    async fn ask(&mut self, method: &str, params: &Value) -> Result<Value, ProviderError> {
        let wanted = self.server.next_number();
        let sent = self.server.ask_in_order(wanted, method, params);
        sent.map_err(refused)?;
        while let Some(message) = self.incoming.recv().await {
            match message {
                Incoming::Finished { number, answer, .. } if number == wanted => {
                    return answer.map_err(refused);
                }
                message => self.take_in(message)?,
            }
        }
        Err(refused(Refusal::Ended))
    }

    fn take_in(&mut self, message: Incoming) -> Result<(), ProviderError> {
        match message {
            Incoming::Notice { method, params } if method == "session/update" => {
                self.conversation.update(&params, Instant::now());
            }
            Incoming::Request { id, method, .. } => {
                self.server.answer(&id, not_offered(method));
            }
            Incoming::Ended(end) => return Err(ProviderError(ended(&end))),
            Incoming::Notice { .. } | Incoming::Finished { .. } => {}
        }
        Ok(())
    }

    /// The program tells how hard a model can think only while it is chosen.
    async fn catalog(&mut self, cwd: &str) -> Result<Catalog, ProviderError> {
        let params = json!({ "cwd": cwd, "mcpServers": [] });
        let opened = self.ask("session/new", &params).await?;
        self.conversation.opened(&opened, true);
        let mut catalog = self.conversation.offer.catalog();
        catalog.modes = self.conversation.state().modes;
        let usual = self.conversation.state().model;
        for model in &mut catalog.models {
            self.choose(&model.id).await?;
            (model.thinking, model.default_thinking) = self.conversation.levels();
        }
        if let Some(usual) = usual {
            self.choose(&usual).await?;
        }
        Ok(catalog)
    }

    async fn choose(&mut self, model: &str) -> Result<(), ProviderError> {
        if self.conversation.state().model.as_deref() == Some(model) {
            return Ok(());
        }
        let option = self.conversation.offer.option("model", None);
        let id = option.map(|option| option["id"].clone());
        let session = self.conversation.session();
        let params = json!({ "sessionId": session, "configId": id, "value": model });
        let answer = self.ask("session/set_config_option", &params).await?;
        self.conversation.offer.update(&answer["configOptions"]);
        Ok(())
    }

    async fn search(&mut self, search: &Search) -> Result<Vec<Earlier>, ProviderError> {
        let end = Instant::now() + SEARCH_LIMIT;
        let mut found: Vec<(jiff::Timestamp, Earlier)> = vec![];
        let mut cursor = Value::Null;
        loop {
            let mut params = Map::new();
            if let Some(cwd) = &search.cwd {
                params.insert("cwd".into(), cwd.as_str().into());
            }
            if !cursor.is_null() {
                params.insert("cursor".into(), cursor.clone());
            }
            let is_enough = found.len() >= search.limit && !cursor.is_null();
            let params = params.into();
            let page = self.ask("session/list", &params);
            let page = match is_enough {
                false => page.await?,
                true => match tokio::time::timeout_at(end.into(), page).await {
                    Ok(page) => page?,
                    Err(_) => break,
                },
            };
            let sessions = page["sessions"].as_array().into_iter().flatten();
            found.extend(sessions.filter_map(|session| {
                let text = |name: &str| session[name].as_str().map(str::to_owned);
                let changed_at = text("updatedAt").and_then(|at| at.parse().ok());
                let changed_at = changed_at.unwrap_or(jiff::Timestamp::UNIX_EPOCH);
                let earlier = Earlier {
                    id: handle(session["sessionId"].as_str()?),
                    cwd: text("cwd")?,
                    title: text("title"),
                    first_prompt: None,
                    last_prompt: None,
                    changed_at: format!("{changed_at:.3}"),
                };
                Some((changed_at, earlier))
            }));
            cursor = page["nextCursor"].clone();
            if cursor.is_null() || found.len() >= search.scan.max(search.limit) {
                break;
            }
        }
        found.sort_by(|(a, _), (b, _)| b.cmp(a));
        found.truncate(search.limit);
        Ok(found.into_iter().map(|(_, earlier)| earlier).collect())
    }

    async fn read(&mut self, native: &str, cwd: &str) -> Result<Past, ProviderError> {
        self.conversation.resume(native, true);
        let params = json!({ "sessionId": native, "cwd": cwd, "mcpServers": [] });
        self.ask("session/load", &params).await?;
        if !setup::repeats_first(&self.about["agentInfo"]) {
            loop {
                let next = tokio::time::timeout(REPEAT_PAUSE, self.incoming.recv());
                match next.await {
                    Ok(Some(message)) => self.take_in(message)?,
                    Ok(None) => return Err(refused(Refusal::Ended)),
                    Err(_) => break,
                }
            }
        }
        let rows = self.conversation.read().into_iter();
        Ok(Past {
            metadata: saved(native),
            rows: rows.map(|item| Row { item, at: None }).collect(),
            ..Past::default()
        })
    }

    /// Closes the conversation that nobody needs any more, and ends the program.
    async fn close(self) {
        let session = self.conversation.session();
        if !session.is_empty() {
            let about = json!({ "sessionId": session });
            let closed = self.server.ask_within(CLOSE_LIMIT, "session/close", about);
            if let Err(error) = closed.await {
                tracing::debug!(%error, "Antigravity did not close its conversation");
            }
        }
        self.server.close().await;
    }
}

impl Provider for Antigravity {
    /// Paseo passes the answer on to a plugin, which says nothing about it.
    fn answered_in_vain(&self, _: &str) -> Result<(), ProviderError> {
        Ok(())
    }

    fn about(&self) -> About {
        About {
            label: "Antigravity".into(),
            description: "Antigravity CLI on your host".into(),
            docs: Some(
                "https://paseo.sh/docs/supported-providers/antigravity#troubleshooting".into(),
            ),
            icon: Some(include_str!("antigravity/icon.svg").into()),
            default_mode: Some(setup::FULL_ACCESS.into()),
            // In Paseo it is a plugin.
            custom: true,
            ..About::default()
        }
    }

    fn catalog<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        Box::pin(self.list(cwd))
    }

    fn pages(&self) -> Option<Pages> {
        Some(Pages {
            install: "https://antigravity.google/docs/getting-started?tab=cli",
            update: None,
        })
    }

    fn inspect(&self) -> BoxFuture<'_, Result<Installation, ProviderError>> {
        Box::pin(async {
            let Some(launch) = self.installed() else {
                return Ok(Installation::Missing);
            };
            let said = setup::said(&launch).await;
            let version = said.map_err(|failure| ProviderError(failure.message))?;
            Ok(Installation::Present { version })
        })
    }

    fn report(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { Some(self.described().await) })
    }

    fn offers_same_everywhere(&self) -> bool {
        true
    }

    fn is_slow_to_ask(&self) -> bool {
        true
    }

    fn program(&self) -> Option<PathBuf> {
        self.launch.find()
    }

    fn is_there(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async {
            Ok(match self.installed() {
                Some(launch) => setup::check_version(&launch).await.is_ok(),
                None => false,
            })
        })
    }

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        Box::pin(self.converse(opening))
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
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Past>, ProviderError>> {
        Box::pin(self.read(session, cwd))
    }
}

/// What Antigravity may ask of the daemon.
fn can() -> Value {
    json!({ "elicitation": { "form": {} } })
}

/// The answer to a request for something that the daemon does not offer. Files and commands get an
/// empty one, as in Paseo, although nothing was done.
fn not_offered(method: String) -> Result<Value, Refused> {
    match &*method {
        "fs/read_text_file" | "terminal/create" | "terminal/output" | "terminal/wait_for_exit" => {
            Ok(Value::Null)
        }
        "fs/write_text_file" | "terminal/release" | "terminal/kill" => Ok(json!({})),
        _ => Err(Refused::Unknown(method)),
    }
}

async fn in_time<T>(
    started: impl Future<Output = Result<T, ProviderError>>,
) -> Result<T, ProviderError> {
    let late = || ProviderError(format!("ACP provider {ID} did not initialize"));
    tokio::time::timeout(START_LIMIT, started)
        .await
        .map_err(|_| late())?
}

/// How Paseo names a conversation of a plugin's provider.
fn handle(native: &str) -> String {
    let native = Value::from(native);
    format!(r#"plugin:{{"version":1,"data":{{"sessionId":{native}}}}}"#)
}

/// What Paseo saves about the conversation besides its name.
fn saved(native: &str) -> Map<String, Value> {
    let known = json!({ "version": 1, "data": { "sessionId": native } });
    Map::from_iter([("pluginProviderPersistence".into(), known)])
}

/// The program's own name for a conversation. Older versions of Paseo saved it as another one.
fn native(handle: &str) -> Option<String> {
    let known: Value = serde_json::from_str(handle.strip_prefix("plugin:")?).ok()?;
    let data = &known["data"];
    let native = data["sessionId"]
        .as_str()
        .or_else(|| data["conversationId"].as_str());
    native.filter(|id| !id.is_empty()).map(Into::into)
}

fn unknown(session: &str) -> ProviderError {
    ProviderError(format!("Antigravity has no conversation '{session}'"))
}

fn refused(refusal: Refusal) -> ProviderError {
    ProviderError(match refusal {
        Refusal::Refused { message, .. } => message,
        Refusal::Ended | Refusal::Lost(_) => "ACP connection closed".into(),
        Refusal::TimedOut => "Antigravity did not answer in time".into(),
    })
}

/// How the user reads that the program is gone.
fn ended(end: &End) -> String {
    let how = match &end.how {
        How::Code(code) => code.to_string(),
        how => how.signal_name().unwrap_or_else(|| "unknown".into()),
    };
    format!("ACP process exited ({how})")
}

/// Why the agent could not go on. Antigravity says this in a message to the user, such as that a
/// quota is used up, and then ends the turn as if all was well.
fn failure(message: &str) -> Option<&str> {
    let framed = || {
        let (_, last) = message.strip_suffix('\n')?.rsplit_once("\n⚠ ")?;
        Some(last)
    };
    let alone = || {
        let text = message.strip_suffix('\n').unwrap_or(message);
        let Some(text) = text.strip_prefix('⚠') else {
            return text;
        };
        text.strip_prefix('\u{fe0f}').unwrap_or(text).trim_start()
    };
    let is_failure = |text: &&str| {
        let kinds = ["agent executor error: ", "failed to construct executor: "];
        let why = kinds.iter().find_map(|kind| text.strip_prefix(kind));
        why.is_some_and(|why| !why.is_empty() && !why.contains(['\r', '\n']))
    };
    let framed = framed().filter(is_failure);
    framed.or_else(|| Some(alone()).filter(is_failure))
}

#[cfg(test)]
mod tests;
