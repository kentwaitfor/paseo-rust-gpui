//! The settings that clients can change while the daemon runs. The user's file keeps them, with
//! everything else that is in it.

use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::Context;
use indexmap::IndexMap;
use paseo_core::git::Limits;
use paseo_core::skills::Selection;
use paseo_protocol::MutableDaemonConfig;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::reload::{self, Files, Reloaded, Variables};
use super::{
    Access, LISTEN, Listen, ProviderSettings, RESUME, Resolved, file, profiles, providers,
    saved_settings, text_at,
};

/// What clients can change, by the part of `config.json` that it is in. It has the same names
/// there as in a request.
const DAEMON: [&str; 10] = [
    "relay",
    "tools",
    "mcp",
    "browserTools",
    "usage",
    "autoArchiveAfterMerge",
    "enableTerminalAgentHooks",
    "appendSystemPrompt",
    "terminalProfiles",
    PROFILES,
];
const AGENTS: [&str; 5] = [
    PROVIDERS,
    METADATA,
    "resumeOnStartup",
    "resumePrompt",
    "idleRuntimeCleanup",
];
/// How many milliseconds a provider may take to say what it offers. Clients see it, and only the
/// file can change it.
const LIMIT: &str = "catalogRefreshTimeoutMs";
const PROFILES: &str = "agentProfiles";
const PROVIDERS: &str = "providers";
const SKILLS: &str = "skills";
/// How names for workspaces and the like are made.
const METADATA: &str = "metadataGeneration";

/// `None` for a number that Paseo does not take.
pub fn catalog_limit(milliseconds: u64) -> Option<Duration> {
    let is_right = (1..=2_147_483_647).contains(&milliseconds);
    is_right.then(|| Duration::from_millis(milliseconds))
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error(
        "Relay is controlled by a daemon launch override. Remove PASEO_RELAY_ENABLED or the relay CLI flag before changing it here."
    )]
    RelayIsFixed,
    #[error("This daemon cannot run plugins yet")]
    Plugins,
    #[error("Speech settings are unavailable for this daemon instance")]
    Speech,
    #[error("{0:#}")]
    Wrong(#[from] anyhow::Error),
}

#[derive(Debug, Default)]
pub struct Settings {
    file: PathBuf,
    access: Mutex<Arc<Access>>,
    /// As the user wrote it before the daemon started.
    main_address: String,
    chosen: Mutex<Map<String, Value>>,
    /// The daemon was started with a choice about the relay, so that clients cannot change it.
    relay_is_fixed: bool,
    /// Held during a change, so that each one starts from the one before.
    changing: tokio::sync::Mutex<()>,
    variables: Variables,
    seen: Mutex<Seen>,
}

/// What the file had.
#[derive(Debug, Default)]
struct Seen {
    /// When the daemon started.
    at_start: Value,
    /// When the daemon last read or changed it, without what the user edited since.
    known: Value,
}

impl Settings {
    /// `saved` is what the file has now.
    pub fn new(file: PathBuf, saved: &Value, app: String) -> Self {
        let mut chosen = json!({
            PROVIDERS: {},
            METADATA: { "providers": [] },
            "autoArchiveAfterMerge": false,
            "enableTerminalAgentHooks": false,
            "idleRuntimeCleanup": true,
            "resumeOnStartup": false,
            "resumePrompt": RESUME,
            "appendSystemPrompt": "",
            SKILLS: {},
        });
        for (part, names) in [("daemon", &DAEMON[..]), ("agents", &AGENTS)] {
            for name in names {
                if let Some(value) = saved[part].get(name).filter(|value| !value.is_null()) {
                    chosen[name] = value.clone();
                }
            }
        }
        if chosen["tools"]["enabled"].is_boolean() && chosen["mcp"]["enabled"] == false {
            // The newer switch counts instead of both older ones.
            chosen["mcp"]["enabled"] = true.into();
        }
        if let Some(limit) = saved["agents"][LIMIT].as_u64() {
            chosen[LIMIT] = limit.into();
        }
        chosen[PROVIDERS] = providers::modern_all(chosen.get(PROVIDERS)).into();
        if chosen[METADATA].is_object() && chosen[METADATA]["providers"].is_null() {
            chosen[METADATA]["providers"] = json!([]);
        }
        if let Some(saved) = chosen[PROFILES].as_array() {
            let modern = saved.iter().cloned();
            let modern = modern.map(|one| profiles::stored(one, &chosen[PROVIDERS]));
            chosen[PROFILES] = modern.collect();
        } else if let Some(chosen) = chosen.as_object_mut() {
            chosen.shift_remove(PROFILES);
        }
        chosen["app"] = json!({ "baseUrl": app });
        chosen["pluginsEnabled"] = saved["pluginsEnabled"].as_bool().unwrap_or(false).into();
        if let Some(selection) = saved.pointer("/agents/skills/selection") {
            chosen[SKILLS] = json!({ "selection": selection });
        }
        Self {
            file,
            access: Mutex::default(),
            main_address: String::new(),
            chosen: Mutex::new(object(chosen)),
            relay_is_fixed: false,
            changing: tokio::sync::Mutex::default(),
            variables: Variables::default(),
            seen: Mutex::new(Seen {
                at_start: saved.clone(),
                known: saved.clone(),
            }),
        }
    }

    /// `variables` are those that the daemon was started with.
    pub fn with_variables(mut self, variables: Variables) -> Self {
        self.variables = variables;
        self
    }

    pub fn with_address(mut self, main: String) -> Self {
        self.main_address = main;
        self
    }

    /// Who may reach the daemon, and the same as clients see it.
    pub fn with_access(mut self, (access, shown): (Access, Map<String, Value>)) -> Self {
        self.access = Mutex::new(Arc::new(access));
        self.lock().extend(shown);
        self
    }

    /// `enabled` can come from the start of the daemon instead of from the file.
    pub fn with_relay(mut self, enabled: bool, is_fixed: bool) -> Self {
        self.relay_is_fixed = is_fixed;
        let mut relay = json!({ "enabled": enabled, "requireProtectedSecurity": true });
        {
            let mut chosen = self.lock();
            if chosen
                .get("relay")
                .is_some_and(|saved| saved["requireProtectedSecurity"] == false)
            {
                relay["requireProtectedSecurity"] = false.into();
            }
            chosen.insert("relay".into(), relay);
        }
        self
    }

    /// The daemon was started with an option that turns its tools off, for everybody or only for
    /// agents. In the second case clients can turn them on again.
    pub fn without_tools(self, for_all: bool, for_agents: bool) -> Self {
        let mut off = Map::new();
        if for_all || for_agents {
            off.insert("tools".into(), json!({ "enabled": false }));
        }
        if for_all {
            off.insert("mcp".into(), json!({ "enabled": false }));
        }
        merge(&mut self.lock(), off);
        self
    }

    /// How many Git commands there may be. Clients see it.
    pub fn with_git(self, limits: Limits) -> Self {
        let git = json!({
            "maxProcessesPerSecond": limits.per_second,
            "maxProcessConcurrency": limits.at_once,
        });
        self.lock().insert("git".into(), git);
        self
    }

    pub fn wants_relay(&self) -> bool {
        self.lock()
            .get("relay")
            .is_some_and(|relay| relay["enabled"] == true)
    }

    /// The hash of the password that the file had when the daemon last read or changed it.
    pub fn saved_password(&self) -> Option<String> {
        text_at(&self.seen().known, "/daemon/auth/password")
    }

    /// Who may reach the daemon now.
    pub fn access(&self) -> Arc<Access> {
        Arc::clone(&self.lock_access())
    }

    /// What the user chose, in the form of the protocol, also where the daemon does not do it yet.
    pub fn chosen(&self) -> Map<String, Value> {
        self.lock().clone()
    }

    /// Whether agents in terminals tell what they do, which needs changes to their own settings.
    pub fn wants_agent_hooks(&self) -> bool {
        self.lock().get("enableTerminalAgentHooks") == Some(&Value::Bool(true))
    }

    pub fn archives_after_merge(&self) -> bool {
        self.lock().get("autoArchiveAfterMerge") == Some(&Value::Bool(true))
    }

    /// What the file has now, also what clients cannot change.
    pub fn saved(&self) -> anyhow::Result<Value> {
        Ok(file::open(&self.file)?.unwrap_or_default())
    }

    /// What agents are told after a restart. `None` if they do not go on by themselves.
    pub fn resume_prompt(&self) -> Option<String> {
        let chosen = self.lock();
        let on = chosen.get("resumeOnStartup") == Some(&Value::Bool(true));
        let prompt = chosen.get("resumePrompt").and_then(Value::as_str);
        prompt.filter(|_| on).map(str::to_owned)
    }

    /// What the user changed about the providers, and providers of their own. Also as it is saved.
    pub fn providers(&self) -> anyhow::Result<(IndexMap<String, ProviderSettings>, Value)> {
        let saved = self.lock().get(PROVIDERS).cloned();
        Ok((providers::read(saved.as_ref())?, saved.unwrap_or_default()))
    }

    /// The page of the web app.
    pub fn app(&self) -> String {
        let chosen = self.lock();
        let page = chosen.get("app").and_then(|app| app["baseUrl"].as_str());
        page.unwrap_or_default().to_owned()
    }

    /// How long a provider may take to say what it offers. `None` if the user chose nothing.
    pub fn catalog_limit(&self) -> Option<Duration> {
        catalog_limit(self.lock().get(LIMIT)?.as_u64()?)
    }

    /// Whether the program of an agent that does nothing for a while is stopped.
    pub fn stops_idle_agents(&self) -> bool {
        self.lock().get("idleRuntimeCleanup") != Some(&Value::Bool(false))
    }

    /// The user's own instructions for every agent. Empty if there are none.
    pub fn instructions(&self) -> String {
        let chosen = self.lock();
        let text = chosen.get("appendSystemPrompt").and_then(Value::as_str);
        text.unwrap_or_default().trim().to_owned()
    }

    /// Takes over the fields of `patch`, and keeps the rest. `false` if nothing is different then.
    pub async fn change(&self, mut patch: Map<String, Value>) -> Result<bool, SettingsError> {
        let _one = self.changing.lock().await;
        let relay = patch.get("relay").and_then(|relay| relay.get("enabled"));
        if self.relay_is_fixed && relay.is_some() {
            return Err(SettingsError::RelayIsFixed);
        }
        if patch.get("pluginsEnabled") == Some(&Value::Bool(true)) || patch.contains_key("plugins")
        {
            return Err(SettingsError::Plugins);
        }
        if patch.contains_key("features") {
            return Err(SettingsError::Speech);
        }
        let removed = patch.remove("removeProviders");
        let removed = removed.and_then(|ids| serde_json::from_value(ids).ok());
        let removed: Vec<String> = removed.unwrap_or_default();
        patch.retain(|name, _| [&DAEMON[..], &AGENTS].concat().contains(&&**name));

        let before = self.chosen();
        let mut next = before.clone();
        follow_older_names(&mut next, &patch);
        let written = patch.remove(PROFILES);
        merge(&mut next, patch.clone());
        if let Some(Value::Array(written)) = written {
            let held = before.get(PROFILES).and_then(Value::as_array);
            let held = held.map_or(&[][..], |held| held);
            let written = written.into_iter();
            let written = written.map(|one| profiles::written(one, &next[PROVIDERS], held));
            let written: Value = written
                .collect::<Result<_, _>>()
                .map_err(anyhow::Error::from)?;
            next.insert(PROFILES.into(), written.clone());
            patch.insert(PROFILES.into(), written);
        }
        remove_providers(&mut next, &removed);
        for provider in entries(&mut next[PROVIDERS]) {
            tidy_shown_models(provider);
        }
        tidy_instructions(&mut next[METADATA]);
        // With a wrong provider in its file the daemon could not start again.
        providers::read(next.get(PROVIDERS))?;

        let changed = next != before;
        // Older profiles have the same meaning in memory, so the file is not known to be right.
        if !changed && removed.is_empty() && !patch.contains_key(PROFILES) {
            return Ok(false);
        }
        self.save(move |file| changed_file(file, patch.clone(), &removed))
            .await?;
        *self.lock() = next;
        Ok(changed)
    }

    /// Keeps the hash of the password that clients need, or takes it away.
    pub async fn save_password(&self, hash: Option<String>) -> Result<(), SettingsError> {
        let _one = self.changing.lock().await;
        let change = move |file| with_password(file, hash.clone());
        Ok(self.save(change).await?)
    }

    /// Which skills the user chose for agent programs. `None` if nobody ever chose.
    pub fn skills(&self) -> Option<Selection> {
        let chosen = self.lock();
        let selection = chosen.get(SKILLS)?.get("selection")?;
        Some(Selection::read(selection))
    }

    /// `false` if nothing is different then.
    pub async fn save_skills(&self, selection: Selection) -> Result<bool, SettingsError> {
        let _one = self.changing.lock().await;
        let skills = json!({ "selection": selection });
        if self.lock().get(SKILLS) == Some(&skills) {
            return Ok(false);
        }
        let own = skills.clone();
        self.save(move |file| with_skills(file, own.clone()))
            .await?;
        self.lock().insert(SKILLS.into(), skills);
        Ok(true)
    }

    /// Changes the file as it is now, because the user may have edited it.
    async fn save(
        &self,
        change: impl Fn(Value) -> Value + Clone + Send + 'static,
    ) -> anyhow::Result<()> {
        let path = self.file.clone();
        let of_file = change.clone();
        let saved = tokio::task::spawn_blocking(move || {
            let changed = of_file(file::open(&path)?.unwrap_or_default());
            file::save(&path, &changed)
        });
        saved.await??;
        let mut seen = self.seen();
        seen.known = change(seen.known.take());
        Ok(())
    }

    /// Reads the file again and takes over what can change while the daemon runs. If anything in
    /// it is wrong, everything stays as it is.
    pub async fn reload(&self) -> Result<Reloaded, SettingsError> {
        let _one = self.changing.lock().await;
        let path = self.file.clone();
        let saved = tokio::task::spawn_blocking(move || saved_settings(&path));
        let now = saved.await.map_err(anyhow::Error::from)??;
        let variable = |name: &str| self.variables.get(name);
        let next = Resolved::read(self.file.clone(), &now, variable)?;
        let Listen { main, more } = next.listen;
        let access = next.settings.access();
        let next = next.settings.chosen();
        serde_json::from_value::<MutableDaemonConfig>(reload::resolved(&next))
            .context("config.json has a wrong setting")?;

        let mut seen = self.seen();
        let files = Files {
            at_start: &seen.at_start,
            known: &seen.known,
            now: &now,
        };
        let mut chosen = self.lock();
        let mut reloaded = reload::compare(&files, &chosen, &next, &self.variables);
        if main != self.main_address {
            reloaded.need_restart.push(LISTEN.into());
            reloaded.need_restart.sort();
        }
        reloaded.more = more;
        *chosen = next;
        *self.lock_access() = access;
        seen.known = now;
        Ok(reloaded)
    }

    /// How many Git commands there may be.
    pub fn git(&self) -> Limits {
        let usual = Limits::default();
        let chosen = self.lock();
        let limit = |name: &str| {
            let limit = chosen.get("git")?.get(name)?;
            NonZeroUsize::deserialize(limit).ok()
        };
        Limits {
            at_once: limit("maxProcessConcurrency").unwrap_or(usual.at_once),
            per_second: limit("maxProcessesPerSecond").unwrap_or(usual.per_second),
        }
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_access(&self) -> MutexGuard<'_, Arc<Access>> {
        self.access.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock(&self) -> MutexGuard<'_, Map<String, Value>> {
        // The settings are replaced in one step, so they are whole after a panic.
        self.chosen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The file with the fields of `patch`.
fn changed_file(file: Value, patch: Map<String, Value>, removed: &[String]) -> Value {
    let mut file = object(file);
    let mut parts = [Map::new(), Map::new()];
    for (name, value) in patch {
        parts[usize::from(AGENTS.contains(&&*name))].insert(name, value);
    }
    let [daemon, mut agents] = parts;
    if !daemon.is_empty() {
        let mut part = object(file.remove("daemon").unwrap_or_default());
        follow_older_names(&mut part, &daemon);
        merge(&mut part, daemon);
        file.insert("daemon".into(), part.into());
    }
    if !agents.is_empty() || !removed.is_empty() {
        let mut part = object(file.remove("agents").unwrap_or_default());
        remove_providers(&mut part, removed);
        if let Some(Value::Object(changed)) = agents.remove(PROVIDERS) {
            let mut all = object(part.remove(PROVIDERS).unwrap_or_default());
            for (id, changed) in changed {
                let one = all.entry(id).or_insert_with(|| json!({}));
                // Unlike in memory, a field of a provider is replaced as a whole.
                for (name, value) in object(changed) {
                    match (name.as_str(), one[&name].as_object_mut(), value) {
                        ("paseoTools", Some(tools), Value::Object(value)) => tools.extend(value),
                        (_, _, value) => one[&name] = value,
                    }
                }
                tidy_shown_models(one);
            }
            part.insert(PROVIDERS.into(), all.into());
        }
        merge(&mut part, agents);
        if let Some(metadata) = part.get_mut(METADATA) {
            tidy_instructions(metadata);
        }
        for name in [PROVIDERS, METADATA] {
            if part.get(name) == Some(&json!({})) {
                part.shift_remove(name);
            }
        }
        file.insert("agents".into(), part.into());
    }
    file.into()
}

fn with_skills(file: Value, skills: Value) -> Value {
    let mut file = object(file);
    let mut agents = object(file.remove("agents").unwrap_or_default());
    agents.insert(SKILLS.into(), skills);
    file.insert("agents".into(), agents.into());
    file.into()
}

fn with_password(file: Value, hash: Option<String>) -> Value {
    let mut file = object(file);
    let mut daemon = object(file.remove("daemon").unwrap_or_default());
    let mut auth = object(daemon.remove("auth").unwrap_or_default());
    match hash {
        Some(hash) => auth.insert("password".into(), hash.into()),
        None => auth.shift_remove("password"),
    };
    if !auth.is_empty() {
        daemon.insert("auth".into(), auth.into());
    }
    if !daemon.is_empty() {
        file.insert("daemon".into(), daemon.into());
    }
    file.into()
}

/// Two switches for the daemon's tools had other names before. The present ones count if the file
/// has them, so they go along.
fn follow_older_names(daemon: &mut Map<String, Value>, patch: &Map<String, Value>) {
    let asked = |path: &str| {
        let (part, rest) = path.split_once('/')?;
        patch.get(part)?.pointer(&format!("/{rest}")).cloned()
    };
    let Some(tools) = daemon.get_mut("tools").filter(|tools| tools.is_object()) else {
        return;
    };
    if let (Some(on), None) = (asked("mcp/injectIntoAgents"), asked("tools/enabled")) {
        tools["enabled"] = on;
    }
    if let (Some(on), None) = (asked("browserTools/enabled"), asked("tools/groups/browser"))
        && let Some(browser) = tools.pointer_mut("/groups/browser")
    {
        *browser = on;
    }
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(fields) => fields,
        _ => Map::new(),
    }
}

fn entries(value: &mut Value) -> impl Iterator<Item = &mut Value> {
    value
        .as_object_mut()
        .into_iter()
        .flatten()
        .map(|(_, one)| one)
}

fn merge(into: &mut Map<String, Value>, from: Map<String, Value>) {
    for (name, value) in from {
        match (into.get_mut(&name), value) {
            (Some(Value::Object(before)), Value::Object(value)) => merge(before, value),
            (_, value) => {
                into.insert(name, value);
            }
        }
    }
}

fn remove_providers(agents: &mut Map<String, Value>, removed: &[String]) {
    if let Some(Value::Object(providers)) = agents.get_mut(PROVIDERS) {
        providers.retain(|id, _| !removed.contains(id));
    }
    let used = agents.get_mut(METADATA);
    if let Some(Value::Array(used)) = used.and_then(|metadata| metadata.get_mut("providers")) {
        used.retain(|one| !removed.iter().any(|id| one["provider"] == **id));
    }
}

/// The first place of a model counts. An empty list means that all models are shown.
fn tidy_shown_models(provider: &mut Value) {
    let Some(Value::Array(models)) = provider.get_mut("shownModels") else {
        return;
    };
    let mut seen = vec![];
    for model in std::mem::take(models) {
        if !seen.contains(&model) {
            seen.push(model);
        }
    }
    if seen.is_empty()
        && let Some(provider) = provider.as_object_mut()
    {
        provider.shift_remove("shownModels");
    } else {
        provider["shownModels"] = seen.into();
    }
}

fn tidy_instructions(metadata: &mut Value) {
    let Some(text) = metadata["instructions"].as_str() else {
        return;
    };
    let text = text.trim().to_owned();
    if !text.is_empty() {
        metadata["instructions"] = text.into();
    } else if let Some(metadata) = metadata.as_object_mut() {
        metadata.shift_remove("instructions");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    struct Test {
        settings: Settings,
        _folder: TestFolder,
    }

    impl Test {
        fn new(saved: &Value) -> Self {
            let folder = TestFolder::new();
            let file = folder.0.join("config.json");
            std::fs::write(&file, saved.to_string()).unwrap();
            Self {
                settings: Settings::new(file, saved, String::new()),
                _folder: folder,
            }
        }

        async fn change(&self, patch: Value) -> Result<bool, String> {
            let changed = self.settings.change(object(patch)).await;
            changed.map_err(|error| error.to_string())
        }

        fn file(&self) -> Value {
            file::open(&self.settings.file).unwrap().unwrap()
        }

        fn chosen(&self) -> Value {
            self.settings.chosen().into()
        }
    }

    #[tokio::test]
    async fn a_change_leaves_the_rest_of_the_file_alone() {
        let test = Test::new(&json!({
            "version": 1,
            "$schema": "own",
            "daemon": { "listen": "127.0.0.1:1", "auth": { "password": file::HASH } },
        }));
        let patch = json!({ "autoArchiveAfterMerge": true, "resumeOnStartup": true, "new": 1 });
        assert_eq!(test.change(patch.clone()).await, Ok(true));
        assert_eq!(test.change(patch).await, Ok(false));
        let expected = json!({
            "version": 1,
            "$schema": "own",
            "daemon": {
                "listen": "127.0.0.1:1",
                "auth": { "password": file::HASH },
                "autoArchiveAfterMerge": true,
            },
            "agents": { "resumeOnStartup": true },
        });
        assert_eq!(test.file(), expected);
        assert_eq!(test.settings.resume_prompt().as_deref(), Some(RESUME));
        assert_eq!(test.chosen()["autoArchiveAfterMerge"], true);
    }

    #[tokio::test]
    async fn providers_are_changed_and_taken_away() {
        let test = Test::new(&json!({ "agents": {
            "providers": {
                "codex": { "env": { "A": "a" }, "enabled": true },
                "own": { "extends": "codex", "label": "Own" },
            },
            "metadataGeneration": { "providers": [{ "provider": "own" }, { "provider": "codex" }] },
        } }));
        let patch = json!({
            "providers": { "codex": { "env": { "B": "b" }, "shownModels": ["m", "n", "m"] } },
            "removeProviders": ["own"],
            "metadataGeneration": { "instructions": " short " },
        });
        assert_eq!(test.change(patch).await, Ok(true));
        let metadata = json!({ "providers": [{ "provider": "codex" }], "instructions": "short" });
        // Paseo treats a provider's fields differently in the file.
        let providers = |env: Value| json!({ "codex": { "env": env, "enabled": true, "shownModels": ["m", "n"] } });
        assert_eq!(
            test.file()["agents"][PROVIDERS],
            providers(json!({ "B": "b" }))
        );
        assert_eq!(test.file()["agents"][METADATA], metadata);
        assert_eq!(
            test.chosen()[PROVIDERS],
            providers(json!({ "A": "a", "B": "b" }))
        );
        assert_eq!(test.chosen()[METADATA], metadata);

        let all = json!({ "providers": { "codex": { "shownModels": [] } } });
        assert_eq!(test.change(all).await, Ok(true));
        assert_eq!(
            test.file()["agents"][PROVIDERS]["codex"].get("shownModels"),
            None
        );
    }

    #[tokio::test]
    async fn what_cannot_work_is_refused_and_not_saved() {
        let saved = json!({ "version": 1 });
        let test = Test::new(&saved);
        for (patch, why) in [
            (
                json!({ "pluginsEnabled": true }),
                "This daemon cannot run plugins yet",
            ),
            (
                json!({ "providers": { "own": { "extends": "codex" } } }),
                "Custom provider \"own\" must declare label.",
            ),
        ] {
            assert_eq!(test.change(patch).await, Err(why.into()));
        }
        assert_eq!(test.file(), saved);
    }

    #[tokio::test]
    async fn the_relay_is_turned_on_and_off_unless_the_start_decided_it() {
        let mut test = Test::new(&json!({ "version": 1 }));
        test.settings = test.settings.with_relay(false, false);
        assert!(!test.settings.wants_relay());
        let on = json!({ "relay": { "enabled": true } });
        assert_eq!(test.change(on.clone()).await, Ok(true));
        assert!(test.settings.wants_relay());
        assert_eq!(test.file()["daemon"]["relay"]["enabled"], true);

        test.settings = test.settings.with_relay(false, true);
        let refused = test.change(on).await.unwrap_err();
        assert!(refused.contains("launch override"), "{refused}");
        assert!(!test.settings.wants_relay());
    }

    #[test]
    fn only_the_file_changes_how_long_a_provider_may_take() {
        let limit = |saved: Value| {
            let settings = Settings::new(PathBuf::new(), &saved, String::new());
            settings.catalog_limit()
        };
        let saved = |limit: i64| json!({ "agents": { LIMIT: limit } });
        assert_eq!(limit(saved(5000)), Some(Duration::from_secs(5)));
        assert_eq!(limit(json!({})), None);
        for wrong in [-1, 0, 2_147_483_648] {
            assert_eq!(limit(saved(wrong)), None);
        }
    }

    #[tokio::test]
    async fn older_names_of_the_tool_switches_still_count() {
        let tools = json!({ "enabled": true, "groups": { "browser": true } });
        let test = Test::new(&json!({ "daemon": { "tools": tools } }));
        let patch =
            json!({ "mcp": { "injectIntoAgents": false }, "browserTools": { "enabled": false } });
        assert_eq!(test.change(patch).await, Ok(true));
        let tools = json!({ "enabled": false, "groups": { "browser": false } });
        assert_eq!(test.file()["daemon"]["tools"], tools);
    }
}
