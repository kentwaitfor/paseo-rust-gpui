//! Agents that speak the Agent Client Protocol over standard input and output. The user names the
//! program in the settings.

mod commands;
mod conversation;
pub mod form;
pub mod offer;
mod report;
pub mod requests;
pub mod server;
pub mod talk;
pub mod tools;

use futures_util::future::BoxFuture;
use paseo_core::agents::{
    About, Capabilities, Catalog, Config, Saved, Session, Setting, ToolServer, ToolServers,
};
use serde_json::{Map, Value, json};
use std::path::PathBuf;

use self::commands::Runner;
use self::conversation::{Conversation, Current};
use self::offer::Offer;
use self::server::{Errors, Incoming, Refused, Server, failed};
use self::talk::{Start, Talk, read_file, write_file};
use super::installed;
use super::program::Launch;
use super::shapes::Shape::{self, Fields, Flag};
use crate::providers::{Opened, Opening, Provider, ProviderError};

/// What providers of this kind extend in the settings.
pub const ID: &str = "acp";

/// The option that answers every request with yes.
const ACCEPT: &str = "auto_accept";
/// The option that keeps tool servers from the agent.
const TOOL_SERVERS: &str = "supportsMcpServers";
/// The option that changes what the daemon says it can do for the agent.
const ABILITIES: &str = "clientCapabilities";

/// Other options are fine, too. Nothing reads them.
const OPTIONS: [(&str, Shape); 3] = [
    (ACCEPT, Flag),
    (TOOL_SERVERS, Flag),
    (
        ABILITIES,
        Fields(&[
            (
                "fs",
                Fields(&[("readTextFile", Flag), ("writeTextFile", Flag)]),
            ),
            ("terminal", Flag),
        ]),
    ),
];

/// Where the agent says what it can do.
const CAN: &str = "agentCapabilities";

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
    added_instructions: Some(false),
};

pub struct Acp {
    /// The user's name for it.
    pub id: String,
    /// What the user calls it in lists.
    pub label: Option<String>,
    pub launch: Launch,
    /// Models that the user named in the settings.
    pub models: Vec<String>,
}

/// What the agent says it can do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Can {
    load: bool,
    resume: bool,
    close: bool,
    /// Tool servers on the web are left out only if the agent says that it has no use for them.
    refuses_http: bool,
}

impl Can {
    fn new(told: &Value) -> Self {
        let sessions = &told["sessionCapabilities"];
        let has = |name: &str| sessions.get(name).is_some_and(|can| !can.is_null());
        Self {
            load: told["loadSession"] == true,
            resume: has("resume"),
            close: has("close"),
            refuses_http: told["mcpCapabilities"]["http"] == false,
        }
    }

    /// Whether a conversation can be opened again after the program ended.
    fn reopen(self) -> bool {
        self.load || self.resume
    }
}

impl Provider for Acp {
    fn about(&self) -> About {
        About {
            label: "ACP".into(),
            description: "Custom ACP provider".into(),
            ..About::default()
        }
    }

    fn catalog<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        Box::pin(async move {
            if self.launch.find().is_none() {
                return Ok(None);
            }
            let launch = self.asked();
            let abilities = abilities(&Map::new());
            // The answer counts for all folders, so it must not matter whether this one still exists.
            let started = Server::start(&launch, None, abilities, Errors::Explained);
            let (server, mut incoming, about) = started.await?;
            let opened = opened(&server, &mut incoming, cwd).await;
            if let Ok(opened) = &opened {
                leave(&server, &about, opened).await;
            }
            server.close().await;
            Ok(Some(Offer::new(&opened?).catalog()))
        })
    }

    fn report(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { Some(self.described().await) })
    }

    fn check(&self, options: &Map<String, Value>) -> Result<(), ProviderError> {
        check(options)
    }

    fn offers_same_everywhere(&self) -> bool {
        true
    }

    fn tells_of_opening(&self) -> bool {
        true
    }

    fn is_slow_to_ask(&self) -> bool {
        true
    }

    fn program(&self) -> Option<PathBuf> {
        self.launch.find()
    }

    fn is_there(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async { Ok(installed::is_there(&self.launch).await) })
    }

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        Box::pin(self.converse(opening))
    }

    fn settings_before<'a>(
        &'a self,
        _config: &'a Config,
    ) -> BoxFuture<'a, Result<Option<Vec<Setting>>, ProviderError>> {
        Box::pin(async { Ok(Some(settings())) })
    }

    fn takes_tool_servers(&self) -> bool {
        true
    }

    fn asks_nobody(&self, options: &Map<String, Value>) -> bool {
        options.get(ACCEPT) == Some(&true.into())
    }

    fn silencer(&self) -> Option<&'static str> {
        Some(ACCEPT)
    }
}

impl Acp {
    /// How the program is started when it is only asked something.
    fn asked(&self) -> Launch {
        let mut launch = self.launch.clone();
        // Nobody asked for a sign-in page.
        let no_browser = ("NO_BROWSER".into(), "true".into());
        launch.environment.extend([no_browser]);
        launch
    }

    /// A new conversation can only begin in a mode that the agent has.
    fn check_mode(&self, mode: &str, talk: &Talk) -> Result<(), ProviderError> {
        let modes = talk.look(|conversation| conversation.offer.modes());
        if mode.is_empty() || modes.iter().any(|known| known.id == mode) {
            return Ok(());
        }
        let known: Vec<_> = modes.iter().map(|mode| &*mode.id).collect();
        let known = match known.is_empty() {
            true => "(none)".into(),
            false => known.join(", "),
        };
        let id = &self.id;
        Err(ProviderError(format!(
            "Invalid mode '{mode}' for provider '{id}'. Available modes: {known}"
        )))
    }

    async fn converse(&self, opening: Opening) -> Result<Opened, ProviderError> {
        let launch = self.launch.for_agent(&opening);
        let Opening {
            cwd,
            config,
            title,
            resume,
            ..
        } = opening;
        let options = config.provider_options.unwrap_or_default();
        check(&options)?;
        if resume.is_none() && launch.find().is_none() {
            let error = format!("Provider '{}' is not available", self.id);
            return Err(ProviderError(error));
        }
        let wanted = Current {
            mode: config.mode,
            model: config.model,
            thinking: config.thinking,
        };
        let tool_servers = config.tool_servers.unwrap_or_default();
        let takes_servers = options.get(TOOL_SERVERS) != Some(&false.into());

        let started = Server::start(&launch, Some(&cwd), abilities(&options), Errors::Explained);
        let (server, incoming, about) = started.await?;
        let can = Can::new(&about[CAN]);
        let given = match takes_servers {
            true => servers(&tool_servers, can),
            false => vec![],
        };
        let accepts = options.get(ACCEPT) == Some(&true.into());
        let names = tool_servers.keys().cloned().collect();
        let start = Start {
            server,
            can,
            conversation: Conversation::new(names, accepts, wanted.clone()),
            runner: Runner::new(cwd.clone(), launch.environment.clone()),
            models: self.models.clone(),
            options,
        };
        let (talk, events) = Talk::new(start, incoming);
        let earlier = resume.as_ref().map(|session| &*session.id);
        let params = json!({ "cwd": cwd, "mcpServers": given });
        let opened = async {
            talk.open(params, earlier).await?;
            if let Some(mode) = wanted.mode.as_deref().filter(|_| resume.is_none()) {
                self.check_mode(mode, &talk)?;
            }
            talk.configure(&wanted, resume.is_some()).await
        };
        if let Err(error) = opened.await {
            crate::providers::Handle::close(&*talk).await;
            return Err(error);
        }

        let mut metadata = json!({ "provider": ID, "cwd": cwd });
        let saved = [
            ("modeId", &wanted.mode),
            ("model", &wanted.model),
            ("thinkingOptionId", &wanted.thinking),
        ];
        for (name, value) in saved {
            if let Some(value) = value {
                metadata[name] = value.as_str().into();
            }
        }
        let title = title.map(|title| title.trim().to_owned());
        let title = Value::from(title.filter(|title| !title.is_empty()));
        metadata["title"] = title.clone();
        let session = talk.look(|conversation| {
            let Current {
                mode,
                model,
                thinking,
            } = conversation.current.clone();
            let id = conversation.session();
            Session {
                id: id.into(),
                native_handle: Some(id.into()),
                metadata: metadata.as_object().cloned().unwrap_or_default(),
                metadata_fixed: true,
                modes: conversation.offer.modes(),
                capabilities: Capabilities {
                    mcp_servers: takes_servers,
                    web_servers: Some(takes_servers && !can.refuses_http),
                    ..CAPABILITIES
                },
                settings: settings(),
                facts: facts(title),
                mode,
                model,
                thinking,
                ..Session::default()
            }
        });
        talk.save(Saved {
            id: session.id.clone(),
            native_handle: session.native_handle.clone(),
            metadata: session.metadata.clone(),
        });
        Ok(Opened {
            session,
            events,
            handle: talk,
        })
    }
}

/// What the user can set besides the model and the mode.
fn settings() -> Vec<Setting> {
    vec![Setting::Toggle {
        key: ACCEPT.into(),
        label: "Auto Accept".into(),
        description: Some("Automatically approves ACP permission prompts.".into()),
        tooltip: Some("Auto accept permission prompts".into()),
        icon: Some("shield-check".into()),
    }]
}

fn facts(title: Value) -> Map<String, Value> {
    let facts = [("title", title), ("updatedAt", Value::Null)];
    let facts = facts.into_iter();
    facts.map(|(name, value)| (name.into(), value)).collect()
}

/// Refuses options that cannot be right. The program may know others.
fn check(options: &Map<String, Value>) -> Result<(), ProviderError> {
    let known = options.iter();
    let known = known.filter(|(name, _)| OPTIONS.iter().any(|(option, _)| option == name));
    let known: Map<_, _> = known
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    const SHAPE: Shape = Fields(&OPTIONS);
    SHAPE.check_all(ID, &known)
}

/// What the daemon can do for the agent. The user's options can say something else.
fn abilities(options: &Map<String, Value>) -> Value {
    let mut all = json!({
        "fs": { "readTextFile": false, "writeTextFile": false },
        "terminal": true,
    });
    let own = options.get(ABILITIES).unwrap_or(&Value::Null);
    for (name, value) in own["fs"].as_object().into_iter().flatten() {
        all["fs"][name] = value.clone();
    }
    if let Some(terminal) = own.get("terminal") {
        all["terminal"] = terminal.clone();
    }
    all
}

/// The agent's tool servers in the protocol's form.
pub fn servers(servers: &ToolServers, can: Can) -> Vec<Value> {
    let pairs = |values: &Option<std::collections::BTreeMap<String, String>>| {
        let values = values.iter().flatten();
        let values = values.map(|(name, value)| json!({ "name": name, "value": value }));
        values.collect::<Vec<_>>()
    };
    let servers = servers.iter().filter_map(|(name, server)| {
        Some(match server {
            ToolServer::Stdio {
                command, args, env, ..
            } => json!({
                "name": name,
                "command": command,
                "args": args.clone().unwrap_or_default(),
                "env": pairs(env),
            }),
            ToolServer::Http(_) if can.refuses_http => return None,
            ToolServer::Http(server) => json!({
                "type": "http", "name": name, "url": server.url, "headers": pairs(&server.headers),
            }),
            ToolServer::Sse(server) => json!({
                "type": "sse", "name": name, "url": server.url, "headers": pairs(&server.headers),
            }),
        })
    });
    servers.collect()
}

/// Waits for the answer to a request from a program that is only asked what it offers.
/// Opens a conversation that nobody uses.
async fn opened(
    server: &Server,
    incoming: &mut tokio::sync::mpsc::UnboundedReceiver<Incoming>,
    cwd: &str,
) -> Result<Value, ProviderError> {
    let number = server.next_number();
    let params = json!({ "cwd": cwd, "mcpServers": [] });
    let sent = server.ask_in_order(number, "session/new", &params);
    sent.map_err(failed)?;
    first_answer(server, incoming, number).await
}

/// Closes such a conversation, if the agent can do that. `about` is how it introduced itself.
async fn leave(server: &Server, about: &Value, opened: &Value) {
    if !Can::new(&about[CAN]).close {
        return;
    }
    let about = json!({ "sessionId": opened["sessionId"] });
    let limit = std::time::Duration::from_secs(2);
    if let Err(error) = server.ask_within(limit, "session/close", about).await {
        tracing::debug!(%error, "an ACP agent did not close its conversation");
    }
}

async fn first_answer(
    server: &Server,
    incoming: &mut tokio::sync::mpsc::UnboundedReceiver<Incoming>,
    wanted: u64,
) -> Result<Value, ProviderError> {
    while let Some(message) = incoming.recv().await {
        match message {
            Incoming::Finished { number, answer, .. } if number == wanted => {
                return answer.map_err(failed);
            }
            Incoming::Request { id, method, params } => {
                let answer = match &*method {
                    "session/request_permission" => {
                        Ok(json!({ "outcome": { "outcome": "cancelled" } }))
                    }
                    "fs/read_text_file" => read_file(&json!({ "path": params["path"] })).await,
                    "fs/write_text_file" => write_file(&params).await,
                    "terminal/create" => {
                        let why = "ACP model probe does not support terminal execution";
                        Err(Refused::Failed(why.into()))
                    }
                    _ => Err(Refused::Unknown(method)),
                };
                server.answer(&id, answer);
            }
            Incoming::Ended(end) => return Err(ProviderError(server::disconnected(&end))),
            Incoming::Finished { .. } | Incoming::Notice { .. } => {}
        }
    }
    Err(ProviderError("ACP agent disconnected".into()))
}

#[cfg(test)]
pub mod tests;
