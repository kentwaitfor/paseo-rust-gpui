//! What the user chooses for an agent that is not there yet.
//!
//! At first the form takes what it was opened with, then what the user chose last, and then what is
//! usual for the provider. It does so once, when the daemon has told of its providers. After that
//! only the user changes it.

use std::collections::BTreeMap;

use paseo_client::creation::NewAgent;
use paseo_client::directory::Choice;
use paseo_client::prompts::Draft;
use paseo_protocol::{AgentProfile, ProviderSnapshotEntry, ProviderSnapshotEntryStatus as Status};
use serde_json::Value;

use crate::controls::models::{Model, by_name, selectable, usual};
use crate::controls::{Controls, Drafted};
use crate::last_used::{Choices, LastUsed};
use crate::own_options::{Available, Options, Setup};
use crate::switching::{find, usual_mode};

/// Before 0.17 this was a level of thinking. Now it is an option beside it.
const ULTRACODE: &str = "ultracode";

/// What a form opens with, such as the setup of the agent whose chat is forked.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Start {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub thinking: Option<String>,
    pub options: BTreeMap<String, Value>,
    pub system_prompt: Option<String>,
}

/// What the daemon says right now.
#[derive(Debug, Clone, Copy, Default)]
pub struct Known<'a> {
    pub is_connected: bool,
    /// `None` until they came.
    pub providers: Option<&'a [ProviderSnapshotEntry]>,
}

impl<'a> Known<'a> {
    fn provider(self, id: &str) -> Option<&'a ProviderSnapshotEntry> {
        find(self.providers, id)
    }

    /// The provider, if it can start agents now.
    fn works(self, id: &str) -> Option<&'a ProviderSnapshotEntry> {
        let works = |entry: &&ProviderSnapshotEntry| {
            entry.status == Status::Ready && entry.enabled != Some(false)
        };
        self.provider(id).filter(works)
    }
}

/// Empty where nothing is chosen.
#[derive(Debug, Clone, Default, PartialEq)]
struct Picked {
    provider: String,
    model: String,
    mode: String,
    thinking: String,
    system_prompt: String,
}

/// What the user chose here. Nothing else changes these.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct ByUser {
    model: bool,
    mode: bool,
    thinking: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Form {
    start: Start,
    picked: Picked,
    by_user: ByUser,
    /// Whether it has taken all that it starts with.
    is_settled: bool,
    options: Options,
}

fn trimmed(text: Option<&str>) -> &str {
    text.map(str::trim).unwrap_or_default()
}

fn first_of<'a>(texts: impl IntoIterator<Item = &'a str>) -> &'a str {
    let mut texts = texts.into_iter();
    texts.find(|text| !text.is_empty()).unwrap_or_default()
}

/// The provider's own ID of a model that may have another name. Empty if it has no such model.
fn own_id<'a>(models: &[&'a Model], model: &str) -> &'a str {
    let model = model.trim();
    let listed = by_name(models, Some(model));
    // Before 0.7.2, this stood for whatever model was usual.
    let listed = listed.or_else(|| usual(models).filter(|_| model == "default"));
    listed.map_or("", |model| &model.id)
}

/// How much the user let a model think last.
fn thought<'a>(models: &[&Model], last: Option<&'a Choices>, model: &str) -> &'a str {
    let Some(all) = last.and_then(|last| last.thinking_by_model.as_ref()) else {
        return "";
    };
    let of = |name: &str| trimmed(all.get(name).map(|level| &**level));
    match by_name(models, Some(model.trim())) {
        Some(model) => {
            let others = model.aliases.iter().flatten();
            first_of([&model.id].into_iter().chain(others).map(|name| of(name)))
        }
        None => of(model),
    }
}

/// The wanted level if the model has it, and otherwise what is usual for the model.
fn level(models: &[&Model], model: &str, wanted: &str) -> String {
    let model = by_name(models, Some(model.trim()));
    let levels = model.and_then(|model| model.thinking_options.as_deref());
    let levels = levels.unwrap_or_default();
    let wanted = wanted.trim();
    let is_there = levels.iter().any(|level| {
        let old = level.metadata.as_ref();
        let old = old.and_then(|metadata| metadata.get("replacesThinkingOptionId")?.as_str());
        level.id == wanted || old == Some(wanted)
    });
    if is_there && !wanted.is_empty() {
        return wanted.into();
    }
    let usual = model.and_then(|model| model.default_thinking_option_id.as_ref());
    let usual = usual.or(levels.first().map(|level| &level.id));
    usual
        .filter(|_| !levels.is_empty())
        .cloned()
        .unwrap_or_default()
}

/// The mode that is usual for a provider, if it can say now.
fn first_mode(entry: Option<&ProviderSnapshotEntry>) -> &str {
    let is_known = |entry: &&ProviderSnapshotEntry| {
        entry.enabled != Some(false) && matches!(entry.status, Status::Ready | Status::Loading)
    };
    let Some(entry) = entry.filter(is_known) else {
        return "";
    };
    let modes = entry.modes.as_deref().unwrap_or_default();
    let usual = usual_mode(entry).unwrap_or_default();
    let is_there = modes.is_empty() || modes.iter().any(|mode| mode.id == usual);
    let first = modes.first().map(|mode| &*mode.id);
    if is_there {
        usual
    } else {
        first.unwrap_or_default()
    }
}

impl Form {
    pub fn new(start: Start) -> Self {
        Self {
            options: Options::new(start.options.clone()),
            start,
            ..Self::default()
        }
    }

    /// `None` until one is chosen.
    pub fn provider(&self) -> Option<&str> {
        Some(&*self.picked.provider).filter(|provider| !provider.is_empty())
    }

    /// Takes over what the daemon says and what the user chose last.
    pub fn follow(&mut self, known: Known<'_>, last: &LastUsed) {
        self.settle(known, last);
        let choices = last.of(&self.picked.provider);
        let options = choices.and_then(|choices| choices.options.clone());
        self.options.remember(options.unwrap_or_default());
    }

    fn settle(&mut self, known: Known<'_>, last: &LastUsed) {
        if self.is_settled || known.providers.is_none() {
            return;
        }
        // The user's own choice of a provider settles the model with it.
        let provider = if self.by_user.model {
            self.picked.provider.clone()
        } else {
            let start = self.start.provider.as_deref();
            let wanted = start.or(last.provider.as_deref());
            wanted.unwrap_or(&self.picked.provider).to_owned()
        };
        let entry = known.provider(&provider);
        let is_waiting = entry.is_some_and(|entry| entry.status != Status::Ready);
        self.is_settled = !is_waiting;
        let last = last.of(&provider);
        // `None` until the provider told them.
        let models = entry.filter(|_| !is_waiting).map(selectable);
        self.go_to(&provider);
        if !provider.is_empty() {
            self.fill(entry, models.as_deref(), last);
        }
        if !self.by_user.model {
            self.picked.system_prompt = trimmed(self.start.system_prompt.as_deref()).into();
        }
    }

    /// Fills in what the user has not chosen. The provider is there already.
    fn fill(
        &mut self,
        entry: Option<&ProviderSnapshotEntry>,
        models: Option<&[&Model]>,
        last: Option<&Choices>,
    ) {
        let own = self.start.provider.as_ref();
        let none = Start::default();
        let is_own = own.is_none_or(|own| *own == self.picked.provider);
        let start = if is_own { &self.start } else { &none };
        let known = models.unwrap_or_default();
        if !self.by_user.mode {
            let before = last.and_then(|last| last.mode.as_deref());
            let texts = [
                trimmed(start.mode.as_deref()),
                trimmed(before),
                first_mode(entry),
            ];
            self.picked.mode = first_of(texts).into();
        }
        let first = trimmed(start.model.as_deref());
        if !self.by_user.model {
            let before = trimmed(last.and_then(|last| last.model.as_deref()));
            self.picked.model = if !first.is_empty() {
                first_of([own_id(known, first), first]).into()
            } else if known.is_empty() || before.is_empty() {
                before.into()
            } else {
                let usual = usual(known).map_or("", |model| &model.id);
                first_of([own_id(known, before), usual]).into()
            };
        }
        if !self.by_user.thinking {
            let same = models.map_or(first, |models| own_id(models, first));
            let is_first = first.is_empty() || same == self.picked.model;
            let start = start.thinking.as_deref().filter(|_| is_first);
            let before = thought(known, last, &self.picked.model);
            self.picked.thinking = first_of([trimmed(start), before]).into();
        }
        if let Some(models) = models {
            self.picked.thinking = level(models, &self.picked.model, &self.picked.thinking);
        }
    }

    /// The options of one provider mean nothing to another one.
    fn go_to(&mut self, provider: &str) {
        if self.provider().is_some_and(|before| before != provider) {
            self.options = Options::default();
        }
        self.picked.provider = provider.into();
    }

    /// Takes a model from the list. False if its provider does not work right now. An empty `model`
    /// is whatever is usual.
    pub fn pick(
        &mut self,
        known: Known<'_>,
        last: &mut LastUsed,
        provider: &str,
        model: &str,
    ) -> bool {
        let is_same = self.picked.provider == provider;
        let Some(entry) = known.works(provider) else {
            return false;
        };
        let models = selectable(entry);
        let usual = usual(&models).map_or("", |model| &model.id);
        let next = first_of([own_id(&models, model), usual]);
        let before = last.of(provider);
        let thinking = if is_same && own_id(&models, &self.picked.model) == next {
            &self.picked.thinking
        } else {
            thought(&models, before, next)
        };
        let thinking = level(&models, next, thinking);
        if !is_same || self.picked.mode.trim().is_empty() {
            let mode = before.and_then(|before| before.mode.as_deref());
            self.picked.mode = first_of([trimmed(mode), first_mode(Some(entry))]).into();
        }
        self.go_to(provider);
        self.picked.model = next.into();
        self.picked.thinking = thinking;
        self.picked.system_prompt.clear();
        self.by_user.model = true;
        let model = first_of([model.trim(), usual]);
        let last = last.change(provider);
        if !model.is_empty() {
            last.model = Some(model.into());
        }
        true
    }

    /// Takes over all that a profile says. What it leaves out is as the user chose it last for the
    /// provider. False if that does not work right now.
    pub fn apply(&mut self, known: Known<'_>, last: &mut LastUsed, profile: &AgentProfile) -> bool {
        let provider = profile.provider.trim();
        let Some(entry) = known.works(provider) else {
            return false;
        };
        let models = selectable(entry);
        let own = |id: &Option<String>| trimmed(id.as_deref()).to_owned();
        let or_before = |own: String, before: Option<&String>| {
            if own.is_empty() {
                before.cloned().unwrap_or_default()
            } else {
                own
            }
        };
        let before = last.of(provider);
        let wanted = before.and_then(|before| before.model.as_ref());
        let wanted = or_before(own(&profile.model), wanted);
        let usual = usual(&models).map_or("", |model| &model.id);
        let model = first_of([own_id(&models, &wanted), usual]);
        let level = level(&models, model, thought(&models, before, model));
        let mode = before.and_then(|before| before.mode.as_ref());
        let mode = or_before(own(&profile.mode_id), mode);
        let modes = entry.modes.as_deref().unwrap_or_default();
        let is_there = |id: &&str| modes.iter().any(|mode| mode.id == **id);
        let mode = Some(&*mode).filter(is_there);
        let default = entry.default_mode_id.as_ref().and_then(Option::as_deref);
        let mode = mode.or(default.filter(is_there));
        let options: BTreeMap<_, _> = profile.options.clone().into_iter().flatten().collect();

        let previous = self.provider().map(ToOwned::to_owned);
        self.go_to(provider);
        self.options.start_over(options.clone());
        self.picked.model = model.into();
        self.picked.mode = mode.unwrap_or_default().into();
        self.picked.thinking = or_before(own(&profile.thinking_option_id), Some(&level));
        self.picked.system_prompt = own(&profile.system_prompt);
        self.by_user = ByUser {
            model: true,
            mode: true,
            thinking: true,
        };
        if let Some(previous) = previous {
            last.forget_mode_without(&previous, known.provider(&previous));
        }
        self.keep_applied(last.change(provider), &options);
        true
    }

    /// The next new agent starts with the same.
    fn keep_applied(&self, last: &mut Choices, options: &BTreeMap<String, Value>) {
        let text = |text: &String| Some(text.clone()).filter(|text| !text.is_empty());
        let model = text(&self.picked.model);
        last.mode = text(&self.picked.mode);
        if let Some(model) = &model
            && !self.picked.thinking.is_empty()
        {
            last.think(model, &self.picked.thinking);
        }
        last.model = model.or(last.model.take());
        last.choose_all(options);
    }

    /// Changes how the agent is to work.
    pub fn choose(&mut self, known: Known<'_>, last: &mut LastUsed, choice: Choice) {
        let provider = self.picked.provider.clone();
        if provider.is_empty() {
            return;
        }
        match choice {
            Choice::Model(id) => {
                self.pick(known, last, &provider, &id);
            }
            Choice::Mode(id) => {
                last.change(&provider).mode = Some(id.clone());
                self.picked.mode = id;
                self.by_user.mode = true;
            }
            Choice::Thinking(id) => {
                let kept = self.keep_ultracode(known);
                if !self.picked.model.is_empty() {
                    let last = last.change(&provider);
                    last.think(&self.picked.model, &id);
                    if let Some(value) = kept {
                        last.choose(ULTRACODE, &value);
                    }
                }
                self.picked.thinking = id;
                self.by_user.thinking = true;
            }
            Choice::Option(key, value) => {
                last.change(&provider).choose(&key, &value);
                self.options.edit(key, value);
            }
            Choice::Several(all) => {
                for one in all {
                    self.choose(known, last, one);
                }
            }
        }
    }

    /// It stays on if the user goes from the old level to another one.
    fn keep_ultracode(&mut self, known: Known<'_>) -> Option<Value> {
        if self.effective(known).thinking != ULTRACODE {
            return None;
        }
        let value = self.options.resolved(ULTRACODE)?.clone();
        self.options.edit(ULTRACODE.into(), value.clone());
        Some(value)
    }

    /// Whether the models of the chosen provider are still to come.
    fn is_loading(&self, known: Known<'_>) -> bool {
        let status = known
            .provider(&self.picked.provider)
            .map(|entry| entry.status);
        let has_failed = matches!(status, Some(Status::Error | Status::Unavailable));
        let is_open = !self.is_settled || status == Some(Status::Loading);
        known.is_connected && !has_failed && (is_open || known.providers.is_none())
    }

    fn models<'a>(&self, known: Known<'a>) -> Vec<&'a Model> {
        let entry = known.provider(&self.picked.provider);
        entry.map(selectable).unwrap_or_default()
    }

    /// What the daemon gets. It is also what the controls show, so a mode that is gone gives way to
    /// the first one.
    fn effective(&self, known: Known<'_>) -> Picked {
        let models = self.models(known);
        let model = match self.picked.model.trim() {
            "" => usual(&models).map_or("", |model| &model.id),
            model => model,
        };
        let listed = models.iter().find(|one| one.id == model);
        let usual = listed.and_then(|model| model.default_thinking_option_id.as_deref());
        let mode = self.picked.mode.trim();
        let entry = known.provider(&self.picked.provider);
        let mut modes = entry
            .and_then(|entry| entry.modes.as_ref())
            .into_iter()
            .flatten();
        let first = modes.clone().next().map_or("", |mode| &mode.id);
        let is_there = self.is_loading(known) || modes.any(|one| one.id == mode);
        Picked {
            provider: self.picked.provider.clone(),
            model: model.into(),
            mode: if is_there { mode } else { first }.into(),
            thinking: first_of([self.picked.thinking.trim(), usual.unwrap_or_default()]).into(),
            system_prompt: self.picked.system_prompt.clone(),
        }
    }

    /// What to ask the daemon about the options, if it was not asked yet. Its answer goes to
    /// [`Self::told`].
    pub fn question(&mut self, known: Known<'_>, folder: &str) -> Option<Setup> {
        if folder.is_empty() || self.provider().is_none() {
            return None;
        }
        let text = |text: String| Some(text).filter(|text| !text.is_empty());
        let picked = self.effective(known);
        let setup = self.options.setup(Setup {
            provider: picked.provider,
            cwd: folder.into(),
            mode_id: text(picked.mode),
            model: text(picked.model),
            thinking_option_id: text(picked.thinking),
            feature_values: None,
            provider_options: None,
        });
        if known.is_connected {
            self.options.question(setup)
        } else {
            self.options.wait_for(&setup);
            None
        }
    }

    /// The agent whose commands the user can write. `None` without a provider.
    pub fn commanded(&self, known: Known<'_>, folder: &str) -> Option<Setup> {
        let provider = self.provider()?;
        let text = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
        let picked = self.effective(known);
        let modes = known
            .provider(provider)
            .and_then(|entry| entry.modes.as_ref());
        // The original takes the chosen mode here, also one that is gone.
        let mode = modes.filter(|modes| !modes.is_empty());
        Some(self.options.setup(Setup {
            provider: provider.into(),
            cwd: folder.trim().into(),
            mode_id: mode.and_then(|_| text(&self.picked.mode)),
            model: text(&picked.model),
            thinking_option_id: text(&picked.thinking),
            feature_values: None,
            provider_options: None,
        }))
    }

    /// The options that there are, and what is chosen.
    pub fn options(&self) -> Available {
        self.options.shown()
    }

    pub fn told(&mut self, setup: Setup, told: Available) {
        self.options.told(setup, told);
    }

    /// Why no agent can start now, for the user. `folder` is where it would work.
    pub fn problem(
        &self,
        known: Known<'_>,
        text: &str,
        has_items: bool,
        folder: Option<&str>,
    ) -> Option<&'static str> {
        let has_models = !self.models(known).is_empty();
        Some(if text.trim().is_empty() && !has_items {
            "Initial prompt is required"
        } else if !known.is_connected {
            "Host is not connected"
        } else if known.providers.is_none_or(<[_]>::is_empty) {
            "No available providers on the selected host"
        } else if self.provider().is_none() {
            "Select model"
        } else if self.is_loading(known) {
            "Model defaults are still loading"
        } else if has_models && self.effective(known).model.is_empty() {
            "No model is available for the selected provider"
        } else if folder.is_none_or(str::is_empty) {
            "Workspace directory not found"
        } else {
            return None;
        })
    }

    /// Keeps all of it for the next new agent.
    pub fn remember(&self, known: Known<'_>, last: &mut LastUsed) {
        let Some(provider) = self.provider() else {
            return;
        };
        let models = self.models(known);
        let listed = by_name(&models, Some(self.picked.model.trim()));
        let model = listed.map_or(&*self.picked.model, |model| &model.id);
        let last = last.change(provider);
        if !model.is_empty() {
            last.model = Some(model.into());
        }
        if !self.picked.mode.is_empty() {
            last.mode = Some(self.picked.mode.clone());
        }
        if !model.is_empty() && !self.picked.thinking.is_empty() {
            last.think(model, &self.picked.thinking);
        }
    }

    /// The agent that the user wants. `draft` is the client's name for what the user wrote.
    pub fn agent(
        &self,
        known: Known<'_>,
        draft: &str,
        workspace: &str,
        folder: &str,
        prompt: Draft,
    ) -> NewAgent {
        let picked = self.effective(known);
        let text = |text: String| Some(text).filter(|text| !text.is_empty());
        NewAgent {
            draft: draft.into(),
            workspace: workspace.into(),
            folder: folder.into(),
            provider: picked.provider,
            model: text(picked.model),
            mode: text(picked.mode),
            thinking: text(picked.thinking),
            options: self.options.own(),
            system_prompt: text(picked.system_prompt),
            prompt,
        }
    }

    pub fn controls(&self, known: Known<'_>) -> Controls {
        Controls::drafted(&Drafted {
            providers: known.providers,
            is_loading: self.is_loading(known),
            provider: &self.picked.provider,
            model: self.picked.model.trim(),
            thinking: self.picked.thinking.trim(),
            mode: self.picked.mode.trim(),
            options: &self.options(),
        })
    }
}

/// `tests/new_agents.rs` compares the choices with those of the original.
#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn providers() -> Vec<ProviderSnapshotEntry> {
        let entries = json!([
            {
                "provider": "own", "status": "ready", "defaultModeId": "ask",
                "modes": [{ "id": "plan", "label": "Plan" }, { "id": "ask", "label": "Ask" }],
                "models": [{
                    "provider": "own", "id": "small", "label": "Small",
                    "thinkingOptions": [
                        { "id": "low", "label": "Low" }, { "id": "high", "label": "High" },
                    ],
                }],
            },
            { "provider": "slow", "status": "loading" },
        ]);
        serde_json::from_value(entries).unwrap()
    }

    #[test]
    fn the_controls_show_what_is_chosen() {
        let providers = providers();
        let (mut form, mut last) = (Form::default(), LastUsed::default());
        let known = Known {
            is_connected: true,
            providers: None,
        };
        form.follow(known, &last);
        assert_eq!(form.controls(known).model, "Loading...");
        let known = Known {
            providers: Some(&providers),
            ..known
        };
        form.follow(known, &last);
        let shown = form.controls(known);
        assert_eq!(shown.model, "Select model");
        assert!(shown.modes.is_empty() && shown.chosen.levels.is_empty());
        assert_eq!(shown.models.providers.len(), 2);

        assert!(!form.pick(known, &mut last, "slow", ""));
        assert!(form.pick(known, &mut last, "own", "small"));
        let shown = form.controls(known);
        assert_eq!(shown.model, "Small");
        assert_eq!(shown.chosen.level_name(), Some("Low"));
        assert_eq!(shown.mode().unwrap().id, "ask");
        // The next new agent starts with it.
        let mut next = Form::default();
        next.follow(known, &last);
        assert_eq!(next.controls(known), shown);
    }

    #[test]
    fn it_says_why_no_agent_can_start() {
        let (mut form, mut last) = (Form::default(), LastUsed::default());
        let providers = providers();
        let nothing = Known::default();
        let problem = |form: &Form, known, text| form.problem(known, text, false, Some("/repo"));
        assert_eq!(
            problem(&form, nothing, " "),
            Some("Initial prompt is required")
        );
        assert_eq!(problem(&form, nothing, "go"), Some("Host is not connected"));
        // A picture is enough of a prompt.
        let why = form.problem(nothing, "", true, None);
        assert_eq!(why, Some("Host is not connected"));
        let known = Known {
            is_connected: true,
            providers: Some(&providers),
        };
        form.follow(known, &last);
        assert_eq!(problem(&form, known, "go"), Some("Select model"));
        form.pick(known, &mut last, "own", "small");
        assert_eq!(problem(&form, known, "go"), None);
        let why = form.problem(known, "go", false, None);
        assert_eq!(why, Some("Workspace directory not found"));
    }
}
