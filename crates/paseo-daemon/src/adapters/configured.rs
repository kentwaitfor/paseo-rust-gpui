//! The providers as the user's settings make them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use paseo_core::agents::{
    About, Catalog, Config, Earlier, Model, OwnModel, Session, Setting, Thinking,
};
use serde_json::{Map, Value};

use super::codex::Endpoint;
use super::program::Launch;
use super::{acp, antigravity, claude, codex, mock, omp, opencode};
use crate::config::{ModelSettings, ProviderSettings};
use crate::providers::{
    Checker, Installation, Levels, Opened, Opening, Pages, Past, Provider, ProviderError, Search,
    Updater,
};

/// Every provider that this daemon can run: its own ones first, then the user's. Their agents get
/// `instructions` besides the provider's own. `home` is the daemon's folder.
pub fn providers(
    mut settings: IndexMap<String, ProviderSettings>,
    development: bool,
    instructions: &str,
    home: &Path,
) -> IndexMap<String, Arc<dyn Provider>> {
    let mut providers = IndexMap::new();
    let helper = claude::SharedHelper::default();
    let mut changes = IndexMap::new();
    let test = development.then_some(mock::ID);
    let own = [claude::ID, codex::ID, opencode::ID, omp::ID]
        .into_iter()
        .chain(test);
    for id in own.chain([antigravity::ID]) {
        let change = settings.shift_remove(id).unwrap_or_default();
        let made = Configured::make(id, id, change.clone(), instructions, home, &helper);
        providers.extend(made.map(|new| (id.into(), new)));
        changes.insert(id, change);
    }
    for (id, own) in settings {
        let Some(base) = own.extends.clone() else {
            // Perhaps for a plugin's provider.
            tracing::debug!(id, "settings for a provider that this daemon does not have");
            continue;
        };
        let own = match changes.get(base.as_str()) {
            Some(change) => over(change, own),
            None => own,
        };
        let made = Configured::make(&id, &base, own, instructions, home, &helper);
        let Some(made) = made else {
            tracing::warn!(id, base, "this daemon cannot run such a provider yet");
            continue;
        };
        providers.insert(id, made);
    }
    providers
}

/// The settings of a provider that is made of another one.
fn over(base: &ProviderSettings, own: ProviderSettings) -> ProviderSettings {
    let mut env = base.env.clone().unwrap_or_default();
    env.extend(own.env.unwrap_or_default());
    let mut disallowed_tools = base.disallowed_tools.clone();
    disallowed_tools.extend(own.disallowed_tools);
    let options = own.options.or(own.params);
    let options = options.or_else(|| base.options.clone().or_else(|| base.params.clone()));
    ProviderSettings {
        env: Some(env),
        command: own.command.or_else(|| base.command.clone()),
        description: own.description.or_else(|| base.description.clone()),
        options,
        params: None,
        disallowed_tools,
        ..own
    }
}

struct Configured {
    provider: Box<dyn Provider>,
    settings: ProviderSettings,
    custom: bool,
}

impl Configured {
    /// `None` if this daemon does not have the provider.
    /// A provider that is not its own base is one of the user's.
    fn make(
        id: &str,
        base: &str,
        mut settings: ProviderSettings,
        instructions: &str,
        home: &Path,
        helper: &claude::SharedHelper,
    ) -> Option<Arc<dyn Provider>> {
        let command = settings.command.take();
        let environment = settings.env.take().unwrap_or_default();
        let launch = Launch::new(base, command.clone(), environment.clone());
        let provider: Box<dyn Provider> = match base {
            claude::ID => Box::new(claude::Claude {
                launch,
                disallowed_tools: std::mem::take(&mut settings.disallowed_tools),
                instructions: instructions.into(),
                helper: helper.clone(),
            }),
            codex::ID => Box::new(codex::Codex {
                // As in Paseo, the plain `codex` never gets one.
                endpoint: (id != base)
                    .then(|| Endpoint::of(id, settings.label.as_deref().unwrap_or(id), &launch))
                    .flatten()
                    .map(Arc::new),
                launch,
                instructions: instructions.into(),
            }),
            antigravity::ID if id == base => Box::new(antigravity::Antigravity::new(
                command,
                environment,
                instructions,
            )),
            acp::ID => Box::new(acp::Acp {
                id: id.into(),
                label: settings.label.clone(),
                launch,
                models: settings
                    .models
                    .iter()
                    .chain(&settings.additional_models)
                    .map(|model| model.id.clone())
                    .collect(),
            }),
            mock::ID => Box::new(mock::Mock::default()),
            omp::ID if id == base => Box::new(omp::Omp),
            opencode::ID => Box::new(opencode::OpenCode {
                launch,
                instructions: instructions.into(),
                home: home.into(),
                server: Default::default(),
            }),
            _ => return None,
        };
        Some(Arc::new(Self {
            provider,
            settings,
            custom: id != base,
        }))
    }

    fn own(&self, models: &[ModelSettings]) -> Vec<OwnModel> {
        let model = |model: &ModelSettings| {
            let chosen = model.thinking_options.as_ref();
            let chosen = chosen.map(|options| {
                let usual = options
                    .iter()
                    .find(|option| option.is_default == Some(true));
                let option = options.iter().map(|option| Thinking {
                    id: option.id.clone(),
                    label: option.label.clone(),
                    description: option.description.clone(),
                    default: option.is_default,
                    ..Thinking::default()
                });
                Levels {
                    all: option.collect(),
                    usual: usual.map(|option| option.id.clone()),
                }
            });
            let levels = chosen.or_else(|| self.provider.thinking(&model.id));
            let (thinking, default_thinking) =
                levels.map(|levels| (levels.all, levels.usual)).unzip();
            OwnModel {
                id: model.id.clone(),
                label: model.label.clone(),
                description: model.description.clone(),
                default: model.is_default,
                default_thinking: default_thinking.flatten(),
                thinking,
            }
        };
        models.iter().map(model).collect()
    }
}

impl Provider for Configured {
    fn about(&self) -> About {
        let about = self.provider.about();
        let settings = &self.settings;
        let mut shown_models: Vec<String> = vec![];
        for model in &settings.shown_models {
            if !shown_models.contains(model) {
                shown_models.push(model.clone());
            }
        }
        About {
            label: settings.label.clone().unwrap_or(about.label),
            description: settings.description.clone().unwrap_or(about.description),
            custom: self.custom || about.custom,
            disabled: settings.enabled.map_or(about.disabled, |on| !on),
            shown_models,
            ..about
        }
    }

    fn catalog<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        Box::pin(async move {
            let Some(mut catalog) = self.provider.catalog(cwd).await? else {
                return Ok(None);
            };
            if !self.settings.models.is_empty() {
                let own = self.own(&self.settings.models).into_iter();
                catalog.models = own.map(Model::from).collect();
            }
            catalog.add(self.own(&self.settings.additional_models));
            catalog.keep_first_of_each();
            Ok(Some(catalog))
        })
    }

    fn offers_same_everywhere(&self) -> bool {
        self.provider.offers_same_everywhere()
    }

    fn reopens_in_turn(&self) -> bool {
        self.provider.reopens_in_turn()
    }

    fn answered_in_vain(&self, request: &str) -> Result<(), ProviderError> {
        self.provider.answered_in_vain(request)
    }

    fn gives_up_calls(&self) -> bool {
        self.provider.gives_up_calls()
    }

    fn tells_of_opening(&self) -> bool {
        self.provider.tells_of_opening()
    }

    fn is_slow_to_ask(&self) -> bool {
        self.provider.is_slow_to_ask()
    }

    fn program(&self) -> Option<PathBuf> {
        self.provider.program()
    }

    fn is_there(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        self.provider.is_there()
    }

    fn open(&self, mut opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        let own = opening.config.provider_options.take().unwrap_or_default();
        opening.config.provider_options = Some(self.options(own));
        self.provider.open(opening)
    }

    fn settings_before<'a>(
        &'a self,
        config: &'a Config,
    ) -> BoxFuture<'a, Result<Option<Vec<Setting>>, ProviderError>> {
        self.provider.settings_before(config)
    }

    fn options(&self, own: Map<String, Value>) -> Map<String, Value> {
        let settings = &self.settings;
        let usual = settings.options.as_ref().or(settings.params.as_ref());
        let mut options = usual.cloned().unwrap_or_default();
        merge(&mut options, own);
        options
    }

    fn check(&self, own: &Map<String, Value>) -> Result<(), ProviderError> {
        self.provider.check(&self.options(own.clone()))
    }

    fn asks_nobody(&self, options: &Map<String, Value>) -> bool {
        self.provider.asks_nobody(options)
    }

    fn silencer(&self) -> Option<&'static str> {
        self.provider.silencer()
    }

    fn modernize(&self, mode: &mut Option<String>, options: &mut Map<String, Value>) {
        self.provider.modernize(mode, options);
    }

    fn takes_tool_servers(&self) -> bool {
        self.provider.takes_tool_servers()
    }

    fn takes_instructions(&self) -> bool {
        self.provider.takes_instructions()
    }

    fn thinking(&self, model: &str) -> Option<Levels> {
        self.provider.thinking(model)
    }

    fn earlier(
        &self,
        search: Search,
    ) -> BoxFuture<'_, Result<Option<Vec<Earlier>>, ProviderError>> {
        self.provider.earlier(search)
    }

    fn past<'a>(
        &'a self,
        session: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Past>, ProviderError>> {
        self.provider.past(session, cwd)
    }

    fn replay<'a>(
        &'a self,
        session: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Past, ProviderError>> {
        self.provider.replay(session, cwd)
    }

    fn pages(&self) -> Option<Pages> {
        self.provider.pages()
    }

    fn inspect(&self) -> BoxFuture<'_, Result<Installation, ProviderError>> {
        self.provider.inspect()
    }

    fn checker(&self) -> Option<&dyn Checker> {
        self.provider.checker()
    }

    fn updater(&self) -> Option<&dyn Updater> {
        self.provider.updater()
    }

    fn report(&self) -> BoxFuture<'_, Option<String>> {
        self.provider.report()
    }

    fn put_away<'a>(
        &'a self,
        session: &'a Session,
        away: bool,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        self.provider.put_away(session, away)
    }
}

/// Puts the agent's own options over the provider's.
fn merge(options: &mut Map<String, Value>, own: Map<String, Value>) {
    for (name, value) in own {
        match (options.get_mut(&name), value) {
            (Some(Value::Object(before)), Value::Object(value)) => merge(before, value),
            (_, value) => {
                options.insert(name, value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Refuses to put a conversation away, and tells which one it was.
    struct Archive;

    impl Provider for Archive {
        fn about(&self) -> About {
            About::default()
        }

        fn catalog<'a>(
            &'a self,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
            Box::pin(async { Ok(None) })
        }

        fn open(&self, _: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
            Box::pin(async { Err(ProviderError("closed".into())) })
        }

        fn put_away<'a>(
            &'a self,
            session: &'a Session,
            away: bool,
        ) -> BoxFuture<'a, Result<(), ProviderError>> {
            Box::pin(async move { Err(ProviderError(format!("{} {away}", session.id))) })
        }
    }

    #[tokio::test]
    async fn the_provider_itself_puts_a_conversation_away() {
        let configured = Configured {
            provider: Box::new(Archive),
            settings: ProviderSettings::default(),
            custom: false,
        };
        let session = Session {
            id: "thread".into(),
            ..Session::default()
        };
        for away in [true, false] {
            let put = configured.put_away(&session, away).await;
            assert_eq!(put, Err(ProviderError(format!("thread {away}"))));
        }
    }

    fn configured(settings: Value) -> IndexMap<String, Arc<dyn Provider>> {
        providers(
            serde_json::from_value(settings).unwrap(),
            false,
            "",
            Path::new("/top/home"),
        )
    }

    #[test]
    fn the_users_providers_come_after_the_usual_ones() {
        let providers = configured(json!({
            "work": { "extends": "claude", "label": "Work", "enabled": false },
            "codex": { "label": "Mine", "shownModels": ["a", "b", "a"] },
            "other": { "extends": "copilot", "label": "Other" },
            "plugin": { "label": "Plugin" },
        }));
        assert_eq!(
            providers.keys().collect::<Vec<_>>(),
            ["claude", "codex", "opencode", "omp", "antigravity", "work"]
        );
        let about = |id: &str| providers[id].about();
        assert_eq!((about("work").custom, about("work").disabled), (true, true));
        assert_eq!(about("work").label, "Work");
        assert!(about("omp").disabled && !about("codex").disabled);
        assert_eq!(about("work").description, about("claude").description);
        assert_eq!(
            (&*about("codex").label, about("codex").custom),
            ("Mine", false)
        );
        assert_eq!(about("codex").shown_models, ["a", "b"]);
    }

    #[tokio::test]
    async fn the_test_provider_has_settings_too() {
        let settings = json!({
            "mock": { "label": "Mine", "additionalModels": [{ "id": "own", "label": "Own" }] },
        });
        let made = |development| {
            providers(
                serde_json::from_value(settings.clone()).unwrap(),
                development,
                "",
                Path::new("/top/home"),
            )
        };
        assert!(!made(false).contains_key("mock"));
        let mock = &made(true)["mock"];
        assert_eq!((&*mock.about().label, mock.about().custom), ("Mine", false));
        let catalog = mock.catalog("/").await.unwrap().unwrap();
        assert!(catalog.models.iter().any(|model| model.id == "own"));
    }

    #[test]
    fn a_provider_takes_over_the_settings_of_its_base() {
        let settings = |value| serde_json::from_value::<ProviderSettings>(value).unwrap();
        let base = settings(json!({
            "command": ["c"], "env": { "A": "1", "B": "1" }, "options": { "x": 1 }, "models":
            [{ "id": "m", "label": "M" }], "disallowedTools": ["T"], "enabled": false,
        }));
        let own = settings(json!({ "env": { "B": "2" }, "disallowedTools": ["U"] }));
        let want = settings(json!({
            "command": ["c"], "env": { "A": "1", "B": "2" }, "options": { "x": 1 },
            "disallowedTools": ["T", "U"],
        }));
        assert_eq!(over(&base, own), want);
    }

    #[tokio::test]
    async fn the_users_models_replace_the_usual_ones_or_join_them() {
        // `sh -c true` stands in for Claude Code. It has no version, and nothing else is asked.
        let claude = |more: Value| {
            let mut claude = json!({
                "command": ["/bin/sh", "-c", "true"], "env": { "CLAUDE_CONFIG_DIR": "/nowhere" },
            });
            claude
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            configured(json!({ "claude": claude }))
        };
        let models = async |more| {
            let providers = claude(more);
            providers["claude"]
                .catalog("/")
                .await
                .unwrap()
                .unwrap()
                .models
        };
        let usual = models(json!({})).await;
        let own = json!({ "id": "own", "label": "Own", "isDefault": true });
        let instead = models(json!({ "models": [own] })).await;
        assert_eq!((instead.len(), &*instead[0].label), (1, "Own"));
        assert!(!instead[0].thinking.is_empty());
        let renamed = json!({ "id": usual[0].id, "label": "Renamed" });
        let more = models(json!({ "additionalModels": [renamed, own] })).await;
        assert_eq!(more.len(), usual.len() + 1);
        assert_eq!(
            (&*more[0].label, &more[0].description),
            ("Renamed", &usual[0].description)
        );
        let default: Vec<_> = more.iter().filter(|model| model.is_default()).collect();
        assert_eq!((default.len(), &*default[0].id), (1, "own"));
    }

    #[test]
    fn an_agents_own_options_win() {
        let Value::Object(mut options) = json!({ "a": { "x": 1, "y": 1 }, "b": 1 }) else {
            unreachable!()
        };
        let Value::Object(own) = json!({ "a": { "y": 2 }, "b": { "z": 1 } }) else {
            unreachable!()
        };
        merge(&mut options, own);
        let want = json!({ "a": { "x": 1, "y": 2 }, "b": { "z": 1 } });
        assert_eq!(Value::Object(options), want);
    }
}
