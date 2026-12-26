//! Agents on disk, one file each, in a folder named after the folder they work in.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use paseo_core::agents::{
    Agent, Attention, Capabilities, Config, Former, Plan, Reason, Saved, Session, ToolPolicy,
    Variables, Visibility,
};
use paseo_core::timeline::Metric;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::adapters::files;

pub struct Records {
    folder: PathBuf,
    known: Mutex<Known>,
}

/// The field for messages that the agent must not get any more. Paseo uses the same one.
const DROPPED: &str = "archivedQueueIds";

type Known = HashMap<String, File>;

#[derive(Default)]
struct File {
    /// More than one if a crash or an older version left another copy. The last one counts.
    paths: Vec<PathBuf>,
    /// What was saved last, with the fields that only Paseo knows.
    fields: Map<String, Value>,
}

/// The parts of a saved agent that this daemon uses.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    id: String,
    provider: String,
    cwd: String,
    workspace_id: Option<String>,
    created_at: String,
    updated_at: String,
    last_activity_at: Option<String>,
    last_user_message_at: Option<String>,
    title: Option<String>,
    #[serde(default)]
    labels: Map<String, Value>,
    #[serde(default)]
    metadata: Map<String, Value>,
    last_mode_id: Option<String>,
    last_status: Option<String>,
    #[serde(default)]
    resume_on_startup: bool,
    /// Who else than the user started it, which only Paseo knows.
    owner: Option<Value>,
    config: Option<SavedConfig>,
    #[serde(default)]
    launch_env: Option<Variables>,
    runtime_info: Option<Runtime>,
    persistence: Option<Persistence>,
    /// Conversations of a kind that this daemon cannot read are left out.
    #[serde(default)]
    previous_sessions: Vec<Value>,
    last_error: Option<String>,
    last_settled_turn_id: Option<String>,
    #[serde(default)]
    requires_attention: bool,
    attention_reason: Option<Reason>,
    attention_timestamp: Option<String>,
    #[serde(default)]
    internal: bool,
    #[serde(default)]
    background: bool,
    archived_at: Option<String>,
    /// Settings of a kind that this daemon does not know are left out.
    #[serde(default)]
    controls: Vec<Value>,
    #[serde(default)]
    session_metrics: Vec<Metric>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedConfig {
    mode_id: Option<String>,
    model: Option<String>,
    thinking_option_id: Option<String>,
    provider_options: Option<Map<String, Value>>,
    system_prompt: Option<String>,
    tool_policy: Option<ToolPolicy>,
    /// Those of a kind that this daemon does not know are left out.
    mcp_servers: Option<Map<String, Value>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Runtime {
    model: Option<String>,
    thinking_option_id: Option<String>,
    #[serde(default)]
    extra: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Persistence {
    session_id: String,
    native_handle: Option<Value>,
    #[serde(default)]
    metadata: Map<String, Value>,
}

impl Records {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            known: Mutex::default(),
        }
    }

    /// Every saved agent. One that cannot be read is left alone and stays out of the lists.
    pub fn load(&self) -> io::Result<Vec<Agent>> {
        // Older versions did not use folders.
        let (folders, mut paths): (Vec<_>, Vec<_>) = entries(&self.folder)?
            .into_iter()
            .partition(|path| path.is_dir());
        for folder in folders {
            paths.extend(entries(&folder)?);
        }
        paths.retain(|path| path.extension().is_some_and(|kind| kind == "json"));
        let mut agents = HashMap::new();
        for path in paths {
            match read(&path) {
                Ok((agent, fields)) => {
                    let mut known = self.known();
                    let file = known.entry(agent.id.clone()).or_default();
                    file.paths.push(path);
                    file.fields = fields;
                    agents.insert(agent.id.clone(), agent);
                }
                Err(error) => {
                    tracing::error!(%error, path = %path.display(), "a saved agent cannot be read");
                }
            }
        }
        Ok(agents.into_values().collect())
    }

    /// Saves an agent over its earlier form, and keeps fields that this daemon does not know.
    pub fn save(&self, agent: &Agent) -> io::Result<()> {
        // Held while writing, so that saves cannot overtake each other.
        let mut known = self.known();
        let file = known.entry(agent.id.clone()).or_default();
        write_fields(agent, &mut file.fields);
        self.write(agent, file)
    }

    /// Notes messages that the agent must not get any more, although they are still in its queue.
    pub fn drop_messages(&self, agent: &str, ids: &[String]) -> io::Result<()> {
        self.change_dropped(agent, |dropped| {
            for id in ids {
                if !dropped.contains(id) {
                    dropped.push(id.clone());
                }
            }
        })
    }

    /// Forgets such messages, because they are out of the queue.
    pub fn forget_dropped(&self, agent: &str, ids: &[String]) -> io::Result<()> {
        self.change_dropped(agent, |dropped| dropped.retain(|id| !ids.contains(id)))
    }

    /// See [`Self::drop_messages`].
    pub fn dropped_messages(&self, agent: &str) -> Vec<String> {
        let known = self.known();
        known
            .get(agent)
            .map(|file| dropped(&file.fields))
            .unwrap_or_default()
    }

    fn change_dropped(&self, agent: &str, change: impl FnOnce(&mut Vec<String>)) -> io::Result<()> {
        let mut known = self.known();
        let Some(file) = known.get_mut(agent) else {
            return Ok(());
        };
        let before = dropped(&file.fields);
        let mut ids = before.clone();
        change(&mut ids);
        if ids == before {
            return Ok(());
        }
        if ids.is_empty() {
            file.fields.shift_remove(DROPPED);
        } else {
            file.fields.insert(DROPPED.into(), json!(ids));
        }
        let text = serde_json::to_string_pretty(&file.fields)?;
        file.paths
            .iter()
            .try_for_each(|path| files::write_private(path, &text))
    }

    fn write(&self, agent: &Agent, file: &mut File) -> io::Result<()> {
        let folder = self.folder.join(folder_name(&agent.cwd));
        files::private_folder(&folder)?;
        let path = folder.join(format!("{}.json", agent.id));
        files::write_private(&path, &serde_json::to_string_pretty(&file.fields)?)?;
        for old in std::mem::replace(&mut file.paths, vec![path.clone()]) {
            // Two spellings can be the same file.
            if !files::same_file(&old, &path)
                && let Err(error) = std::fs::remove_file(&old)
            {
                tracing::warn!(%error, path = %old.display(), "an old copy of an agent stays");
                file.paths.insert(0, old);
            }
        }
        Ok(())
    }

    /// Forgets an agent.
    pub fn delete(&self, id: &str) -> io::Result<()> {
        let mut known = self.known();
        let Some(file) = known.get(id) else {
            return Ok(());
        };
        for path in &file.paths {
            match std::fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        known.remove(id);
        Ok(())
    }

    /// How many files were read, with old copies of the same agent.
    pub fn count_read(&self) -> usize {
        self.known().values().map(|file| file.paths.len()).sum()
    }

    /// Gives an agent that was read here to another daemon, with the fields that this one does not know. It does not
    /// go on there with a turn that was cut short here.
    pub fn give(&self, agent: &Agent, to: &Self) -> io::Result<()> {
        let mut fields = match self.known().get(&agent.id) {
            Some(file) => file.fields.clone(),
            None => return Err(io::ErrorKind::NotFound.into()),
        };
        fields.insert("resumeOnStartup".into(), json!(false));
        if fields.get("lastStatus") == Some(&json!("running")) {
            fields.insert("lastStatus".into(), json!("closed"));
        }
        let folder = to.folder.join(folder_name(&agent.cwd));
        files::private_folder(&folder)?;
        let path = folder.join(format!("{}.json", agent.id));
        files::write_private(&path, serde_json::to_string_pretty(&fields)?)
    }

    fn known(&self) -> std::sync::MutexGuard<'_, Known> {
        // Fields are only a copy of what the agent has, and the next save writes them all again.
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn dropped(fields: &Map<String, Value>) -> Vec<String> {
    let ids = fields.get(DROPPED).and_then(Value::as_array);
    let ids = ids.into_iter().flatten().filter_map(Value::as_str);
    ids.map(str::to_owned).collect()
}

fn entries(folder: &Path) -> io::Result<Vec<PathBuf>> {
    match std::fs::read_dir(folder) {
        Ok(entries) => entries.map(|entry| Ok(entry?.path())).collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(error) => Err(error),
    }
}

/// `/a/b c` becomes `a-b c`.
fn folder_name(cwd: &str) -> String {
    let parts: Vec<_> = cwd.split('/').filter(|part| !part.is_empty()).collect();
    if parts.is_empty() {
        "root".into()
    } else {
        parts.join("-")
    }
}

fn read(path: &Path) -> io::Result<(Agent, Map<String, Value>)> {
    let mut fields: Map<String, Value> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    if let Some(Value::Object(config)) = fields.get_mut("config") {
        rename_options(config);
    }
    let record: Record = serde_json::from_value(Value::Object(fields.clone()))?;
    let mut saved = record.persistence;
    if let Some(saved) = &mut saved {
        // Paseo keeps a copy here, but clients see this part. The ones in `config` count.
        saved.metadata.remove("mcpServers");
    }
    let runtime = fields.get("runtimeInfo").and_then(Value::as_object);
    let mode_left_out = runtime.is_some_and(|runtime| !runtime.contains_key("modeId"));
    let thinking_left_out = runtime.is_none_or(|runtime| !runtime.contains_key("thinkingOptionId"));
    let (model, thinking, facts) = record
        .runtime_info
        .map(|runtime| (runtime.model, runtime.thinking_option_id, runtime.extra))
        .unwrap_or_default();
    let settings = record.controls.into_iter();
    let session = Session {
        id: saved
            .as_ref()
            .map(|saved| saved.session_id.clone())
            .unwrap_or_default(),
        model,
        thinking,
        facts,
        settled: Map::new(),
        settings: settings
            .filter_map(|setting| serde_json::from_value(setting).ok())
            .collect(),
        mode: record.last_mode_id,
        // Its provider says so again once it opens the conversation.
        metadata_fixed: false,
        metadata_in_full: false,
        mode_left_out,
        thinking_left_out,
        modes: vec![],
        capabilities: Capabilities::CLOSED,
        usage_scope: None,
        native_handle: saved.as_ref().and_then(|saved| saved.native_handle.clone()),
        metadata: saved.map(|saved| saved.metadata).unwrap_or_default(),
    };
    let plan = Plan {
        id: record.id,
        provider: record.provider,
        cwd: record.cwd,
        workspace_id: record.workspace_id,
        title: record.title,
        passing_title: None,
        labels: record.labels,
        metadata: record.metadata,
        config: record.config.unwrap_or_default().into(),
        variables: record.launch_env.unwrap_or_default(),
        visibility: match (record.internal, record.background) {
            (true, _) => Visibility::Internal,
            (false, true) => Visibility::Background,
            (false, false) => Visibility::Shown,
        },
    };
    let since = record.attention_timestamp.unwrap_or_default();
    let attention = record
        .attention_reason
        .filter(|_| record.requires_attention)
        .map(|reason| Attention { reason, since });
    let mut agent = Agent::new(plan, session, &record.created_at);
    // Times of one form and time zone, so the later one is also the larger text.
    agent.updated_at = record
        .last_activity_at
        .map_or(record.updated_at.clone(), |at| at.max(record.updated_at));
    agent.last_user_message_at = record.last_user_message_at;
    agent.last_error = record.last_error;
    agent.archived_at = record.archived_at;
    // After a crash there is only the status to go by.
    let cut_short = record.resume_on_startup || record.last_status.as_deref() == Some("running");
    agent.interrupted = cut_short && record.owner.is_none();
    agent.metrics = record.session_metrics;
    agent.former = record.previous_sessions.iter().filter_map(former).collect();
    Ok((
        agent.restore(attention, record.last_settled_turn_id),
        fields,
    ))
}

impl From<SavedConfig> for Config {
    fn from(config: SavedConfig) -> Self {
        let servers = config.mcp_servers.map(|servers| {
            let known = |(name, one)| Some((name, serde_json::from_value(one).ok()?));
            servers.into_iter().filter_map(known).collect()
        });
        Self {
            model: config.model,
            mode: config.mode_id,
            thinking: config.thinking_option_id,
            provider_options: config.provider_options,
            instructions: config.system_prompt,
            tool_servers: servers,
            tool_policy: config.tool_policy,
        }
    }
}

/// What the user chose, from its saved form.
pub(super) fn config(saved: &Value) -> serde_json::Result<Config> {
    SavedConfig::deserialize(saved).map(Into::into)
}

/// What the user chose, in its saved form.
pub(super) fn config_fields(config: &Config) -> Map<String, Value> {
    let all = [
        ("modeId", json!(config.mode)),
        ("model", json!(config.model)),
        ("thinkingOptionId", json!(config.thinking)),
        ("providerOptions", json!(config.provider_options)),
        ("systemPrompt", json!(config.instructions)),
        ("mcpServers", json!(config.tool_servers)),
        ("toolPolicy", json!(config.tool_policy)),
    ];
    let set = all.into_iter().filter(|(_, value)| !value.is_null());
    set.map(|(name, value)| (name.to_owned(), value)).collect()
}

/// A conversation with a provider, from its saved form.
pub(super) fn former(saved: &Value) -> Option<Former> {
    let provider = saved["provider"].as_str()?.to_owned();
    let saved = Persistence::deserialize(saved).ok()?;
    Some(Former {
        provider,
        saved: Saved {
            id: saved.session_id,
            native_handle: saved.native_handle,
            metadata: saved.metadata,
        },
    })
}

/// A conversation with a provider, in its saved form.
pub(super) fn persistence(former: &Former) -> Value {
    let Former { provider, saved } = former;
    let mut form = json!({ "provider": provider, "sessionId": saved.id });
    if let Some(native) = &saved.native_handle {
        form["nativeHandle"] = native.clone();
    }
    form["metadata"] = json!(saved.metadata);
    form
}

/// Until version 0.15 the options of a provider were called `featureValues`.
fn rename_options(config: &mut Map<String, Value>) {
    let Some(Value::Object(mut options)) = config.remove("featureValues") else {
        return;
    };
    if let Some(Value::Object(newer)) = config.remove("providerOptions") {
        options.extend(newer);
    }
    if !options.is_empty() {
        config.insert("providerOptions".into(), Value::Object(options));
    }
}

fn write_fields(agent: &Agent, fields: &mut Map<String, Value>) {
    let session = &agent.session;
    let attention = agent.attention();
    let new = fields.is_empty();
    let was_archived = fields.contains_key("archivedAt");
    if !new && fields.get("provider") != Some(&json!(agent.provider)) {
        // These are about the conversation with the last provider.
        for name in [
            "config",
            "runtimeInfo",
            "controls",
            "sessionMetrics",
            "lastSettledTurnId",
        ] {
            fields.remove(name);
        }
    }
    let mut set = |name: &str, value: Value| {
        fields.insert(name.into(), value);
    };
    set("id", json!(agent.id));
    set("provider", json!(agent.provider));
    set("cwd", json!(agent.cwd));
    if let Some(workspace) = &agent.workspace_id {
        set("workspaceId", json!(workspace));
    }
    set("createdAt", json!(agent.created_at));
    set("updatedAt", json!(agent.updated_at));
    set("lastActivityAt", json!(agent.updated_at));
    set("lastUserMessageAt", json!(agent.last_user_message_at));
    set("title", json!(agent.title));
    set("labels", json!(agent.labels));
    set("metadata", json!(agent.metadata));
    if !agent.variables.is_empty() {
        set("launchEnv", json!(agent.variables));
    }
    set("lastStatus", json!(agent.status()));
    set(
        "lastModeId",
        json!(session.mode.as_ref().or(agent.config.mode.as_ref())),
    );
    let mut config = match fields.remove("config") {
        Some(Value::Object(config)) => config,
        _ => Map::new(),
    };
    // What the user can take away does not stay from the last time.
    for name in ["modeId", "model", "thinkingOptionId", "providerOptions"] {
        config.remove(name);
    }
    config.extend(config_fields(&agent.config));
    let mut set = |name: &str, value: Value| {
        fields.insert(name.into(), value);
    };
    set("config", Value::Object(config));
    // The provider may know its model before it can go back to the conversation.
    if !session.id.is_empty() || session.model.is_some() {
        let id = Some(&session.id).filter(|id| !id.is_empty());
        // Paseo also keeps facts here that only some providers have.
        let mut runtime = match fields.remove("runtimeInfo") {
            Some(Value::Object(runtime)) => runtime,
            _ => Map::new(),
        };
        for (name, value) in [
            ("provider", json!(agent.provider)),
            ("sessionId", json!(id)),
            ("model", json!(session.model)),
        ] {
            runtime.insert(name.into(), value);
        }
        if !session.mode_left_out {
            runtime.insert("modeId".into(), json!(session.mode));
        }
        if session.thinking.is_some() || !session.thinking_left_out {
            runtime.insert("thinkingOptionId".into(), json!(session.thinking));
        }
        if !session.facts.is_empty() {
            runtime.insert("extra".into(), json!(session.facts));
        }
        fields.insert("runtimeInfo".into(), Value::Object(runtime));
    }
    let mut set = |name: &str, value: Value| {
        fields.insert(name.into(), value);
    };
    if new || !session.settings.is_empty() {
        set("controls", json!(session.settings));
    }
    if agent.visibility == Visibility::Background {
        set("background", json!(true));
    }
    if new {
        set("internal", json!(false));
    }
    set("resumeOnStartup", json!(agent.interrupted));
    // Without a turn there is no conversation to go back to.
    let conversation = agent.conversation();
    set("persistence", json!(conversation.as_ref().map(persistence)));
    if !agent.former.is_empty() {
        let former: Vec<_> = agent.former.iter().map(persistence).collect();
        set("previousSessions", former.into());
    }
    if !agent.metrics.is_empty() {
        set("sessionMetrics", json!(agent.metrics));
    }
    if let Some(turn) = agent.last_turn() {
        set("lastSettledTurnId", json!(turn));
    }
    set("requiresAttention", json!(attention.is_some()));
    set(
        "attentionReason",
        json!(attention.map(|attention| attention.reason)),
    );
    set(
        "attentionTimestamp",
        json!(attention.map(|attention| &attention.since)),
    );
    if agent.archived_at.is_some() || was_archived {
        set("archivedAt", json!(agent.archived_at));
    }
    match &agent.last_error {
        Some(error) => set("lastError", json!(error)),
        None => {
            fields.remove("lastError");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use paseo_core::agents::{Change, Outcome, Status};

    use super::*;
    use crate::adapters::files::TestFolder;

    fn agent() -> Agent {
        let plan = Plan {
            id: "a".into(),
            provider: "p".into(),
            cwd: "/x/y z".into(),
            config: Config {
                mode: Some("m".into()),
                ..Config::default()
            },
            ..Plan::default()
        };
        let session = Session {
            id: "s".into(),
            mode: Some("m".into()),
            metadata: Map::from_iter([("k".into(), json!(1))]),
            ..Session::default()
        };
        Agent::new(plan, session, "2026-01-01T00:00:00.000Z")
    }

    #[test]
    fn dropped_messages_stay_noted_until_they_are_out_of_the_queue() {
        let folder = TestFolder::new();
        let records = Records::new(folder.0.clone());
        let ids = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        records.drop_messages("a", &ids(&["1"])).unwrap();
        assert!(records.dropped_messages("a").is_empty());
        records.save(&agent()).unwrap();
        records.drop_messages("a", &ids(&["1", "2"])).unwrap();
        records.drop_messages("a", &ids(&["2", "3"])).unwrap();
        records.save(&agent()).unwrap();

        let again = Records::new(folder.0.clone());
        again.load().unwrap();
        assert_eq!(again.dropped_messages("a"), ["1", "2", "3"]);
        again.forget_dropped("a", &ids(&["1", "3"])).unwrap();
        assert_eq!(again.dropped_messages("a"), ["2"]);
        again.forget_dropped("a", &ids(&["2"])).unwrap();
        let file = fs::read_to_string(folder.0.join("x-y z/a.json")).unwrap();
        assert!(!file.contains(DROPPED));
    }

    #[test]
    fn an_agent_in_the_background_stays_there() {
        let folder = TestFolder::new();
        let mut agent = agent();
        agent.visibility = Visibility::Background;
        let records = Records::new(folder.0.clone());
        records.save(&agent).unwrap();
        let read = Records::new(folder.0.clone()).load().unwrap();
        assert_eq!(read[0].visibility, Visibility::Background);
    }

    #[test]
    fn an_agent_keeps_its_own_tools_and_instructions_in_paseos_form() {
        let folder = TestFolder::new();
        let servers = json!({
            "hub": { "type": "http", "url": "https://hub.example", "headers": { "Key": "k" } },
            "own": { "type": "stdio", "command": "run", "env": { "A": "b" }, "alwaysLoad": true },
        });
        let approved = json!({ "kind": "mcp", "server": "hub", "tool": "read" });
        let policy = json!({ "preapproved": [approved], "unmatched": "deny", "denyMessage": "no" });
        let mut agent = agent();
        agent.config.instructions = Some("be brief".into());
        agent.config.tool_servers = serde_json::from_value(servers.clone()).unwrap();
        agent.config.tool_policy = serde_json::from_value(policy.clone()).unwrap();
        Records::new(folder.0.clone()).save(&agent).unwrap();

        let path = folder.0.join("x-y z/a.json");
        let mut file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let config = json!({
            "modeId": "m", "systemPrompt": "be brief", "mcpServers": servers, "toolPolicy": policy,
        });
        assert_eq!(file["config"], config);

        // Paseo also keeps the servers in the part that clients see.
        file["persistence"]["metadata"]["mcpServers"] = file["config"]["mcpServers"].clone();
        fs::write(&path, file.to_string()).unwrap();
        let loaded = Records::new(folder.0.clone()).load().unwrap();
        assert_eq!(loaded[0].config, agent.config);
        assert_eq!(loaded[0].session.metadata, agent.session.metadata);
    }

    #[test]
    fn a_choice_that_is_taken_away_does_not_come_back() {
        let folder = TestFolder::new();
        let mut agent = agent();
        agent.session.id = "s".into();
        agent.change(&Change::Model(Some("m".into())));
        agent.change(&Change::Thinking(Some("low".into())));
        agent.change(&Change::Options(Map::from_iter([("o".into(), json!(1))])));
        let records = Records::new(folder.0.clone());
        records.save(&agent).unwrap();
        agent.change(&Change::Model(None));
        agent.change(&Change::Thinking(None));
        agent.change(&Change::Options(Map::from_iter([(
            "o".into(),
            Value::Null,
        )])));
        records.save(&agent).unwrap();
        let loaded = Records::new(folder.0.clone()).load().unwrap();
        assert_eq!(loaded[0].config, agent.config);
        assert_eq!(loaded[0].session.thinking, None);
    }

    #[test]
    fn an_agent_comes_back_closed_with_its_result_and_its_session() {
        let folder = TestFolder::new();
        let mut agent = agent();
        agent.ready("2026-01-01T00:00:01.000Z");
        agent.start("t".into(), "2026-01-01T00:00:02.000Z").unwrap();
        let outcome = Outcome::Failed {
            error: "e".into(),
            code: None,
            details: None,
        };
        agent.end("t", &outcome, "2026-01-01T00:00:03.000Z");
        agent.metrics = vec![Metric::new("Cost", "$1")];
        Records::new(folder.0.clone()).save(&agent).unwrap();
        assert!(folder.0.join("x-y z/a.json").exists());

        let loaded = Records::new(folder.0.clone()).load().unwrap();
        let [loaded] = loaded.as_slice() else {
            panic!("one agent was saved");
        };
        assert_eq!(loaded.status(), Status::Closed);
        assert_eq!(loaded.attention(), agent.attention());
        assert_eq!(loaded.last_turn(), Some("t"));
        assert_eq!(loaded.last_error.as_deref(), Some("e"));
        assert_eq!(loaded.updated_at, agent.updated_at);
        assert_eq!(loaded.session.id, "s");
        assert_eq!(loaded.session.metadata, agent.session.metadata);
        assert_eq!(loaded.config, agent.config);
        assert_eq!(loaded.metrics, agent.metrics);
    }

    #[test]
    fn an_agent_without_a_session_gets_none_from_saving() {
        let folder = TestFolder::new();
        let mut agent = agent();
        agent.session = Session::default();
        Records::new(folder.0.clone()).save(&agent).unwrap();
        let text = std::fs::read_to_string(folder.0.join("x-y z/a.json")).unwrap();
        let saved: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(saved.get("persistence"), Some(&Value::Null));
        let loaded = Records::new(folder.0.clone()).load().unwrap();
        assert_eq!(loaded[0].session.id, "");
    }

    #[test]
    fn saving_keeps_fields_that_only_paseo_knows_and_a_broken_file_stays() {
        let folder = TestFolder::new();
        let first = Records::new(folder.0.clone());
        first.save(&agent()).unwrap();
        let path = folder.0.join("x-y z/a.json");
        let mut saved: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        saved["owner"] = json!({ "kind": "daemon" });
        saved["config"]["systemPrompt"] = json!("be brief");
        saved["runtimeInfo"]["extra"] = json!({ "k": 1 });
        std::fs::write(&path, saved.to_string()).unwrap();
        let broken = folder.0.join("x-y z/b.json");
        std::fs::write(&broken, "{").unwrap();

        let records = Records::new(folder.0.clone());
        let agents = records.load().unwrap();
        assert_eq!(agents.len(), 1);
        records.save(&agents[0]).unwrap();
        let again: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(again["owner"], saved["owner"]);
        assert_eq!(again["config"], saved["config"]);
        assert_eq!(again["runtimeInfo"], saved["runtimeInfo"]);
        assert_eq!(std::fs::read_to_string(broken).unwrap(), "{");
    }

    #[test]
    fn older_facts_without_a_mode_stay_without_it() {
        let folder = TestFolder::new();
        Records::new(folder.0.clone()).save(&agent()).unwrap();
        let path = folder.0.join("x-y z/a.json");
        let read = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
        let mut saved = read();
        assert_eq!(saved["runtimeInfo"]["modeId"], "m");
        let facts = saved["runtimeInfo"].as_object_mut().unwrap();
        facts.shift_remove("modeId");
        fs::write(&path, saved.to_string()).unwrap();

        let records = Records::new(folder.0.clone());
        let agents = records.load().unwrap();
        assert!(agents[0].session.mode_left_out);
        assert_eq!(agents[0].session.mode.as_deref(), Some("m"));
        records.save(&agents[0]).unwrap();
        assert_eq!(read()["runtimeInfo"], saved["runtimeInfo"]);
    }

    #[test]
    fn a_file_of_an_older_version_moves_when_it_is_saved() {
        let folder = TestFolder::new();
        let first = Records::new(folder.0.clone());
        first.save(&agent()).unwrap();
        let (new, old) = (folder.0.join("x-y z/a.json"), folder.0.join("a.json"));
        let mut saved: Value =
            serde_json::from_str(&std::fs::read_to_string(&new).unwrap()).unwrap();
        saved["config"] =
            json!({ "featureValues": { "a": 1, "b": 1 }, "providerOptions": { "a": 2 } });
        std::fs::write(&old, saved.to_string()).unwrap();
        std::fs::remove_file(&new).unwrap();

        let records = Records::new(folder.0.clone());
        let agents = records.load().unwrap();
        let options = agents[0].config.provider_options.clone();
        assert_eq!(options.map(Value::Object), Some(json!({ "a": 2, "b": 1 })));
        records.save(&agents[0]).unwrap();
        assert!(new.exists() && !old.exists());

        // A crash before the old file was removed.
        std::fs::copy(&new, &old).unwrap();
        let records = Records::new(folder.0.clone());
        assert_eq!(records.load().unwrap().len(), 1);
        records.delete("a").unwrap();
        assert!(!new.exists() && !old.exists());
    }

    #[test]
    fn a_turn_that_a_crash_cut_short_is_noticed() {
        let folder = TestFolder::new();
        let mut agent = agent();
        agent.ready("2026-01-01T00:00:01.000Z");
        agent.start("t".into(), "2026-01-01T00:00:02.000Z").unwrap();
        Records::new(folder.0.clone()).save(&agent).unwrap();
        let records = Records::new(folder.0.clone());
        let mut loaded = records.load().unwrap().remove(0);
        assert!(loaded.interrupted);
        records.save(&loaded).unwrap();
        assert!(Records::new(folder.0.clone()).load().unwrap()[0].interrupted);
        loaded.interrupted = false;
        records.save(&loaded).unwrap();
        assert!(!Records::new(folder.0.clone()).load().unwrap()[0].interrupted);
    }
}
