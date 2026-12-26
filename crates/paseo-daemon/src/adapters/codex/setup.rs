//! What Codex offers to choose from, and what each choice means in its own words.

use paseo_core::agents::{Catalog, Change, Choice, Mode, Model, Setting, Thinking, patch};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::ID;
use super::options::{self, OLD_SPEED};
use super::server::Server;
use crate::adapters::child::Refusal;
use crate::providers::{ProviderError, refuse_fixed_options};

/// The mode of an agent for which nobody chose one. Codex's own settings apply then.
pub const DEFAULT_MODE: &str = "auto";
/// The version that added a second model that answers approval questions.
const REVIEWS_SINCE: Version = Version(0, 115, 0);
/// The version that takes the Flex speed without naming it among a model's speeds.
const FLEX_SINCE: Version = Version(0, 156, 0);

pub const SPEED: &str = "service_tier";
pub const PLAN: &str = "plan_mode";
pub const NORMAL: &str = "default";
const PLANNING: &str = "plan";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// Reads what `codex --version` prints, such as "codex-cli 0.180.0".
    pub fn parse(printed: &str) -> Option<Self> {
        let number = printed.split_whitespace().next_back()?;
        let mut parts = number.split(['.', '-', '+']).map(str::parse);
        let mut next = || parts.next()?.ok();
        Some(Self(next()?, next()?, next()?))
    }
}

/// What a mode lets Codex do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    approval: &'static str,
    sandbox: &'static str,
    reviewer: &'static str,
}

impl Preset {
    pub fn of(mode: &str) -> Result<Self, ProviderError> {
        let (approval, sandbox, reviewer) = match mode {
            "read-only" => ("on-request", "read-only", "user"),
            "auto" => ("on-request", "workspace-write", "user"),
            "auto-review" => ("on-request", "workspace-write", "auto_review"),
            "full-access" => ("never", "danger-full-access", "user"),
            _ => {
                return Err(ProviderError(format!(
                    "Invalid Codex mode \"{mode}\". Valid modes are: read-only, auto, \
                     auto-review, full-access"
                )));
            }
        };
        Ok(Self {
            approval,
            sandbox,
            reviewer,
        })
    }

    /// Adds the mode to a new conversation. The user's own options win.
    pub fn for_thread(self, params: &mut Value, options: &Map<String, Value>) {
        if !options.contains_key("approval_policy") {
            params["approvalPolicy"] = self.approval.into();
        }
        if !options.contains_key("sandbox_mode") {
            params["sandbox"] = self.sandbox.into();
        }
        params["approvalsReviewer"] = self.reviewer.into();
    }

    /// Adds the mode to a turn, which wants the sandbox in more words.
    pub fn for_turn(self, params: &mut Value, options: &Map<String, Value>) {
        if !options.contains_key("approval_policy") {
            params["approvalPolicy"] = self.approval.into();
        }
        if !options.contains_key("sandbox_mode") {
            params["sandboxPolicy"] = match self.sandbox {
                "read-only" => json!({ "type": "readOnly" }),
                "danger-full-access" => json!({ "type": "dangerFullAccess" }),
                _ => {
                    let more = &options.get("sandbox_workspace_write");
                    let more = |name: &str| more.and_then(|more| more.get(name)).cloned();
                    let on = |name| more(name).unwrap_or(Value::Bool(false));
                    json!({
                        "type": "workspaceWrite",
                        "writableRoots": more("writable_roots").unwrap_or_else(|| json!([])),
                        "networkAccess": on("network_access"),
                        "excludeSlashTmp": on("exclude_slash_tmp"),
                        "excludeTmpdirEnvVar": on("exclude_tmpdir_env_var"),
                    })
                }
            };
        }
        params["approvalsReviewer"] = self.reviewer.into();
    }
}

pub fn modes(version: Option<Version>) -> Vec<Mode> {
    let mode = |id: &str, label: &str, description: &str, icon: &str, tier: &str| Mode {
        id: id.into(),
        label: label.into(),
        description: Some(description.into()),
        icon: Some(icon.into()),
        color_tier: Some(tier.into()),
        permission_tier: Some(tier.into()),
        unattended: (tier == "dangerous").then_some(true),
    };
    let mut modes = vec![mode(
        DEFAULT_MODE,
        "Default Permissions",
        "Edit files and run commands with Codex's default approval flow.",
        "Shield",
        "moderate",
    )];
    if version.is_none_or(|version| version >= REVIEWS_SINCE) {
        modes.push(mode(
            "auto-review",
            "Auto-review",
            "Same workspace-write permissions as Default, but eligible `on-request` approvals \
             are routed through the auto-reviewer subagent.",
            "ShieldCheck",
            "moderate",
        ));
    }
    modes.push(mode(
        "full-access",
        "Full Access",
        "Edit files, run commands, and access the network without additional prompts.",
        "ShieldOff",
        "dangerous",
    ));
    modes
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Offered {
    pub id: String,
    display_name: String,
    description: String,
    hidden: bool,
    is_default: Option<bool>,
    supported_reasoning_efforts: Vec<Effort>,
    pub default_reasoning_effort: Option<String>,
    service_tiers: Vec<Speed>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Effort {
    reasoning_effort: String,
    #[serde(default)]
    description: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Speed {
    id: String,
    name: String,
}

/// Every page of Codex's models. The ones that Codex hides are left out.
pub async fn models(server: &Server) -> Result<Vec<Offered>, ProviderError> {
    let mut models: Vec<Offered> = vec![];
    let mut params = json!({});
    loop {
        let page = server.ask("model/list", params).await?;
        let found = page["data"].as_array().into_iter().flatten();
        for model in found {
            match Offered::deserialize(model) {
                Ok(model) if !model.hidden && !model.id.is_empty() => models.push(model),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "Codex described a model in a new way"),
            }
        }
        match page["nextCursor"].as_str() {
            Some(next) => params = json!({ "cursor": next }),
            None => return Ok(models),
        }
    }
}

/// The model and the effort in the user's own Codex settings.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Defaults {
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Defaults {
    /// Fills what is not chosen from the user's settings, and then from what Codex offers.
    pub async fn filled(mut self, server: &Server, models: &[Offered]) -> Self {
        if self.model.is_none() || self.effort.is_none() {
            let saved = defaults(server).await;
            self.model = self.model.or(saved.model);
            self.effort = self.effort.or(saved.effort);
        }
        let own = models
            .iter()
            .find(|offered| Some(&offered.id) == self.model.as_ref());
        if let Some(offered) = own.or_else(|| default_model(models)) {
            let effort = || some_choice(offered.default_reasoning_effort.as_deref());
            self.effort = self.effort.or_else(effort);
            self.model = self.model.or_else(|| Some(offered.id.clone()));
        }
        self
    }
}

pub async fn defaults(server: &Server) -> Defaults {
    let saved = chosen(
        server.ask("getUserSavedConfig", json!({})).await,
        "modelReasoningEffort",
    );
    if saved.model.is_some() && saved.effort.is_some() {
        return saved;
    }
    let read = chosen(
        server.ask("config/read", json!({})).await,
        "model_reasoning_effort",
    );
    Defaults {
        model: saved.model.or(read.model),
        effort: saved.effort.or(read.effort),
    }
}

/// A version that does not know the question has other ways to answer it.
fn chosen(answer: Result<Value, Refusal>, effort: &str) -> Defaults {
    match answer {
        Ok(answer) => Defaults {
            model: some_choice(answer["config"]["model"].as_str()),
            effort: some_choice(answer["config"][effort].as_str()),
        },
        Err(error) => {
            tracing::debug!(%error, "Codex's settings cannot be read this way");
            Defaults::default()
        }
    }
}

/// "default" is what clients send for no choice.
pub fn some_choice(choice: Option<&str>) -> Option<String> {
    let choice = choice.map(str::trim);
    let choice = choice.filter(|choice| !choice.is_empty() && *choice != "default");
    choice.map(str::to_owned)
}

pub fn default_model(models: &[Offered]) -> Option<&Offered> {
    models
        .iter()
        .find(|model| model.is_default == Some(true))
        .or(models.first())
}

pub fn catalog(models: &[Offered], defaults: &Defaults, version: Option<Version>) -> Catalog {
    let configured = models
        .iter()
        .find(|model| Some(&model.id) == defaults.model.as_ref());
    let models = models.iter().map(|model| {
        let efforts = &model.supported_reasoning_efforts;
        let known = |id: &&String| efforts.iter().any(|e| e.reasoning_effort == **id);
        let default = defaults.effort.as_ref().filter(known);
        let default = default.or(model.default_reasoning_effort.as_ref());
        let default = default.or(efforts.first().map(|effort| &effort.reasoning_effort));
        let metadata = json!({
            "model": model.id,
            "defaultReasoningEffort": model.default_reasoning_effort,
            "supportedReasoningEfforts": efforts.iter().map(|effort| json!({
                "reasoningEffort": effort.reasoning_effort,
                "description": effort.description,
            })).collect::<Vec<_>>(),
        });
        Model {
            id: model.id.clone(),
            label: label(&model.display_name),
            description: Some(model.description.clone()),
            default: match configured {
                Some(configured) => Some(configured.id == model.id),
                None => model.is_default,
            },
            thinking: efforts
                .iter()
                .map(|effort| thinking(effort, default))
                .collect(),
            default_thinking: default.cloned(),
            metadata: metadata.as_object().cloned().unwrap_or_default(),
            ..Model::default()
        }
    });
    Catalog {
        models: models.collect(),
        modes: modes(version),
    }
}

fn thinking(effort: &Effort, usual: Option<&String>) -> Thinking {
    Thinking {
        id: effort.reasoning_effort.clone(),
        label: effort.reasoning_effort.clone(),
        description: Some(effort.description.clone()),
        default: Some(Some(&effort.reasoning_effort) == usual),
        metadata: Map::new(),
    }
}

/// Codex writes some names as "gpt-5".
fn label(name: &str) -> String {
    let words = name.split_inclusive(|c: char| !c.is_alphanumeric() && c != '_');
    let words = words.map(|word| match word.strip_prefix("gpt") {
        Some(rest) if !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') => {
            format!("GPT{rest}")
        }
        _ => word.to_owned(),
    });
    words.collect()
}

/// What one installed Codex can do.
pub struct Offer {
    pub version: Option<Version>,
    pub models: Vec<Offered>,
    /// How Codex works: at once, or with a plan first. Codex calls it the collaboration mode.
    pub styles: Vec<Value>,
}

impl Offer {
    /// The model that the user chose, or Codex's usual one. `None` if Codex does not list it.
    pub fn model(&self, chosen: Option<&str>) -> Option<&Offered> {
        match chosen {
            Some(chosen) => self.models.iter().find(|model| model.id == chosen),
            None => default_model(&self.models),
        }
    }

    pub fn settings(&self, model: Option<&str>) -> Vec<Setting> {
        let can_plan = self.styles.iter().any(|style| style["mode"] == PLANNING);
        settings(self.model(model), self.version, can_plan)
    }

    /// The speed that a turn runs with. One that the model does not have counts as normal.
    pub fn speed(&self, model: Option<&str>, options: &Map<String, Value>) -> String {
        let wanted = options.get(SPEED).and_then(Value::as_str);
        let speed = wanted.and_then(|wanted| self.named_speed(model, wanted));
        speed.unwrap_or_else(|| NORMAL.into())
    }

    /// What else the options become when a conversation is opened with them: a speed gets Codex's own
    /// name, and one that the model does not have turns into the normal one.
    pub fn settle(&self, model: Option<&str>, options: &Map<String, Value>) -> Map<String, Value> {
        let mut settled = Map::new();
        if let Some(wanted) = options.get(SPEED).and_then(Value::as_str) {
            let speed = self.speed(model, options);
            if speed != wanted {
                settled.insert(SPEED.into(), speed.into());
            }
        }
        settled
    }

    /// Codex's own name for a speed. `None` if the model does not have it.
    fn named_speed(&self, model: Option<&str>, wanted: &str) -> Option<String> {
        if wanted == NORMAL {
            return Some(NORMAL.into());
        }
        let speeds = speeds(self.model(model), self.version);
        let mut speeds = speeds.into_iter();
        let speed = speeds.find(|speed| {
            speed.id == wanted || (wanted == "fast" && speed.name.eq_ignore_ascii_case(wanted))
        });
        speed.map(|speed| speed.id)
    }

    /// The way of working that fits the options. `None` if this Codex cannot choose.
    pub fn style(&self, options: &Map<String, Value>) -> Option<&Value> {
        let wanted = if plans(options) { PLANNING } else { "default" };
        self.styles.iter().find(|style| style["mode"] == wanted)
    }

    /// Something for clients to show.
    pub fn facts(&self, options: &Map<String, Value>) -> Map<String, Value> {
        let name = self.style(options).and_then(|style| style["name"].as_str());
        let name = name.map(|name| ("collaborationMode".to_owned(), name.into()));
        name.into_iter().collect()
    }

    /// What else changes with the model: a speed that it does not have turns into the normal one,
    /// so that going back to the other model does not bring the more expensive speed back.
    pub fn lost_speed(&self, model: Option<&str>, options: &Map<String, Value>) -> Option<Change> {
        let speed = options.get(SPEED)?.as_str()?;
        if self.models.is_empty() || self.named_speed(model, speed).is_some() {
            return None;
        }
        Some(Change::Options(Map::from_iter([(
            SPEED.into(),
            NORMAL.into(),
        )])))
    }

    /// Puts new values into the options. Returns what they became besides, which is a speed under
    /// Codex's own name.
    pub fn change_options(
        &self,
        model: Option<&str>,
        options: &mut Map<String, Value>,
        new: &Map<String, Value>,
    ) -> Result<Option<Change>, ProviderError> {
        let mut own = new.clone();
        options::rename_speed(&mut own)?;
        let differs = |name: &&String| {
            let before = options.get(name.as_str()).unwrap_or(&Value::Null);
            ![SPEED, PLAN].contains(&name.as_str()) && *before != own[name.as_str()]
        };
        refuse_fixed_options(ID, own.keys().filter(differs))?;
        let mut changed = options.clone();
        patch(&mut changed, &own);
        options::check(&changed)?;
        if let Some(wanted) = own.get(SPEED).and_then(Value::as_str) {
            let named = self.named_speed(model, wanted);
            let same = options.get(SPEED).is_some_and(|before| *before == wanted);
            if named.is_none() && !same {
                let model = model.unwrap_or("default");
                return Err(ProviderError(format!(
                    "Codex speed '{wanted}' is not available for model '{model}'"
                )));
            }
            if let Some(named) = named {
                own.insert(SPEED.into(), named.into());
            }
        }
        patch(options, &own);
        let mut besides: Map<_, _> = own.into_iter().collect();
        besides.retain(|name, value| new.get(name) != Some(value));
        if new.contains_key(OLD_SPEED) {
            besides.insert(OLD_SPEED.into(), Value::Null);
        }
        Ok((!besides.is_empty()).then_some(Change::Options(besides)))
    }
}

fn settings(model: Option<&Offered>, version: Option<Version>, can_plan: bool) -> Vec<Setting> {
    let mut settings = vec![];
    let speeds = speeds(model, version);
    if !speeds.is_empty() {
        let choice = |value: &str, label: &str| Choice {
            value: value.into(),
            label: label.into(),
        };
        let more = speeds.iter().map(|speed| choice(&speed.id, &speed.name));
        settings.push(Setting::Select {
            key: SPEED.into(),
            label: "Speed".into(),
            description: Some("Choose processing speed. Faster tiers increase usage.".into()),
            tooltip: Some("Select speed".into()),
            icon: Some("zap".into()),
            desktop_trigger: Some("icon".into()),
            default_value: Some(NORMAL.into()),
            choices: [choice(NORMAL, "Normal")].into_iter().chain(more).collect(),
        });
    }
    if can_plan {
        settings.push(Setting::Toggle {
            key: PLAN.into(),
            label: "Plan".into(),
            description: Some("Switch Codex into planning-only collaboration mode".into()),
            tooltip: Some("Toggle plan mode".into()),
            icon: Some("list-todo".into()),
        });
    }
    settings
}

fn speeds(model: Option<&Offered>, version: Option<Version>) -> Vec<Speed> {
    let speeds = model.map(|model| model.service_tiers.clone());
    let mut speeds = speeds.unwrap_or_default();
    let takes_flex = version.is_some_and(|version| version >= FLEX_SINCE);
    if takes_flex && speeds.iter().all(|speed| speed.id != "flex") {
        let (id, name) = ("flex".into(), "Flex".into());
        speeds.insert(0, Speed { id, name });
    }
    speeds
}

pub fn plans(options: &Map<String, Value>) -> bool {
    options.get(PLAN) == Some(&Value::Bool(true))
}

/// The options that are Codex's own settings.
pub fn for_codex(options: &Map<String, Value>) -> Map<String, Value> {
    let mut options = options.clone();
    options.shift_remove(SPEED);
    options.shift_remove(PLAN);
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, default: bool) -> Offered {
        let model = json!({
            "id": id, "displayName": "gpt-6 Mini", "isDefault": default,
            "supportedReasoningEfforts": [
                { "reasoningEffort": "low", "description": "Fast" },
                { "reasoningEffort": "high", "description": "Deep" },
            ],
            "defaultReasoningEffort": "low",
            "serviceTiers": [{ "id": "priority", "name": "Fast", "description": "" }],
        });
        Offered::deserialize(model).unwrap()
    }

    #[test]
    fn versions_are_compared_by_number() {
        let version = Version::parse("codex-cli 0.180.0\n").unwrap();
        assert!(version >= FLEX_SINCE && Version(0, 99, 0) < REVIEWS_SINCE);
        assert_eq!(
            Version::parse("codex-cli 0.9.1-alpha.2"),
            Some(Version(0, 9, 1))
        );
        assert_eq!(Version::parse("unknown"), None);
    }

    #[test]
    fn the_users_own_settings_decide_the_defaults() {
        let models = [model("a", true), model("b", false)];
        let own = Defaults {
            model: Some("b".into()),
            effort: Some("high".into()),
        };
        let offered = catalog(&models, &own, None);
        let defaults: Vec<_> = offered.models.iter().map(|model| model.default).collect();
        assert_eq!(defaults, [Some(false), Some(true)]);
        let levels = offered.models[0].thinking.iter();
        let levels: Vec<_> = levels.map(|level| level.default).collect();
        assert_eq!(levels, [Some(false), Some(true)]);
        assert_eq!(offered.models[0].default_thinking.as_deref(), Some("high"));
        assert_eq!(offered.models[0].label, "GPT-6 Mini");

        // A model that Codex does not list, and an effort that no model has.
        let other = Defaults {
            model: Some("c".into()),
            effort: Some("none".into()),
        };
        let offered = catalog(&models, &other, None);
        assert!(offered.models[0].is_default());
        assert_eq!(offered.models[0].default_thinking.as_deref(), Some("low"));
    }

    #[test]
    fn a_speed_that_the_model_lacks_is_normal() {
        let speed = |wanted: &str, version| {
            let options = Map::from_iter([(SPEED.into(), wanted.into())]);
            offer(version).speed(Some("a"), &options)
        };
        assert_eq!(speed("fast", None), "priority");
        assert_eq!(speed("flex", None), "default");
        assert_eq!(speed("flex", Some(FLEX_SINCE)), "flex");
    }

    #[test]
    fn a_conversation_opens_with_a_speed_that_the_model_has() {
        let settled = |model: &str, options: Value| {
            Value::from(offer(None).settle(Some(model), options.as_object().unwrap()))
        };
        let fast = json!({ "service_tier": "fast", "plan_mode": true });
        assert_eq!(
            settled("a", fast.clone()),
            json!({ "service_tier": "priority" })
        );
        assert_eq!(settled("slow", fast), json!({ "service_tier": "default" }));
        assert_eq!(
            settled("a", json!({ "service_tier": "priority" })),
            json!({})
        );
        assert_eq!(settled("a", json!({})), json!({}));
    }

    fn offer(version: Option<Version>) -> Offer {
        let slow = json!({ "id": "slow" });
        Offer {
            version,
            models: vec![model("a", true), Offered::deserialize(slow).unwrap()],
            styles: vec![],
        }
    }

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn a_new_speed_gets_codexs_own_name() {
        let offer = offer(None);
        let mut options = map(json!({ "sandbox_mode": "read-only" }));
        let mut change = |new| offer.change_options(None, &mut options, &map(new));
        let same = change(json!({ "service_tier": "priority", "sandbox_mode": "read-only" }));
        assert_eq!(same, Ok(None));
        let besides = |value| Ok(Some(Change::Options(map(value))));
        let fast = change(json!({ "service_tier": "fast" }));
        assert_eq!(fast, besides(json!({ "service_tier": "priority" })));
        let old = change(json!({ "fast_mode": true }));
        assert_eq!(
            old,
            besides(json!({ "service_tier": "priority", "fast_mode": null }))
        );
        let error = |result: Result<_, ProviderError>| result.unwrap_err().0;
        assert_eq!(
            error(change(json!({ "service_tier": "warp" }))),
            "Codex speed 'warp' is not available for model 'default'"
        );
        assert_eq!(
            error(change(json!({ "sandbox_mode": null, "odd name": 1 }))),
            "Invalid providerOptions for 'codex': providerOptions.sandbox_mode: cannot change on \
             a running session; it applies when the agent is opened; providerOptions[\"odd \
             name\"]: cannot change on a running session; it applies when the agent is opened"
        );
        let want = json!({ "sandbox_mode": "read-only", "service_tier": "priority" });
        assert_eq!(options, map(want));
    }

    #[test]
    fn a_model_without_the_chosen_speed_goes_back_to_normal() {
        let options = map(json!({ "service_tier": "priority" }));
        let offer = offer(None);
        assert_eq!(offer.lost_speed(Some("a"), &options), None);
        let normal = Change::Options(map(json!({ "service_tier": "default" })));
        assert_eq!(offer.lost_speed(Some("slow"), &options), Some(normal));
        assert_eq!(offer.lost_speed(Some("slow"), &Map::new()), None);
    }

    #[test]
    fn the_users_own_sandbox_wins_over_the_mode() {
        let preset = Preset::of("full-access").unwrap();
        let options = json!({ "sandbox_mode": "read-only" });
        let mut turn = json!({});
        preset.for_turn(&mut turn, options.as_object().unwrap());
        assert_eq!(
            turn,
            json!({ "approvalPolicy": "never", "approvalsReviewer": "user" })
        );
        assert!(Preset::of("yolo").is_err());
    }
}
