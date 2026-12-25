//! Going on with another provider in the same chat.
//!
//! A model of another provider does not count at once. It is staged, and goes with the next message.
//! Until then the user can change how the new provider works, or cancel.

use std::collections::{BTreeMap, BTreeSet};

use paseo_client::directory::Choice;
use paseo_client::prompts::Switch;
use paseo_protocol::{
    AgentOptionControl, AgentProfile, AgentSnapshotPayload,
    ListProviderFeaturesRequestMessageDraftConfig, ProviderSnapshotEntry, QueuedProviderSwitch,
};
use serde_json::Value;

use crate::controls::models::{selectable, usual};
use crate::controls::{Chosen, Runs};
use crate::profiles;

/// How the user wants a provider to work. The daemon says which options it has then.
pub type Setup = ListProviderFeaturesRequestMessageDraftConfig;

type Values = BTreeMap<String, Value>;

/// What the daemon says to a [`Setup`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Available {
    pub controls: Vec<AgentOptionControl>,
    pub options: BTreeMap<String, Value>,
}

/// The options of a provider that no agent has yet. Only the daemon knows what they mean, so it gets
/// all of them, and what it answers is shown.
#[derive(Debug, Clone, Default, PartialEq)]
struct Options {
    /// What the message had that was taken back from the queue.
    seed: Values,
    /// What the user chose since. Null takes an option back.
    edits: Values,
    asked: Option<Setup>,
    told: Option<(Setup, Available)>,
    /// The keys of all controls that there were so far.
    drawn: BTreeSet<String>,
}

fn without_nulls(values: Values) -> Values {
    let is_there = |(_, value): &(String, Value)| !value.is_null();
    values.into_iter().filter(is_there).collect()
}

impl Options {
    /// What goes to the daemon. A choice for a control that another model does not have waits until
    /// there is such a control again.
    fn own(&self) -> Values {
        let told = self.told.iter().flat_map(|(_, told)| &told.controls);
        let now: BTreeSet<_> = told.map(key).collect();
        let applies = |key: &str| !self.drawn.contains(key) || now.contains(key);
        let edits = self.edits.iter().filter(|(key, _)| applies(key));
        let mut own = self.seed.clone();
        own.extend(edits.map(|(key, value)| (key.clone(), value.clone())));
        without_nulls(own)
    }

    /// The last answer stays while the next one is on its way, together with what was chosen since.
    fn shown(&self) -> Available {
        let Some((setup, told)) = &self.told else {
            return Available::default();
        };
        let mut told = told.clone();
        if self.asked.as_ref() != Some(setup) {
            told.options.extend(self.edits.clone());
            told.options = without_nulls(told.options);
        }
        told
    }
}

fn key(control: &AgentOptionControl) -> &str {
    match control {
        AgentOptionControl::Toggle(control) => &control.key,
        AgentOptionControl::Select(control) => &control.key,
    }
}

/// The provider for the next message, and how it is to work.
#[derive(Debug, Clone, PartialEq)]
pub struct Staged {
    /// Tells it apart from others that were staged.
    number: u64,
    /// Another one with each choice.
    revision: u64,
    pub(crate) provider: String,
    pub(crate) model: Option<String>,
    pub(crate) mode: Option<String>,
    pub(crate) thinking: Option<String>,
    options: Options,
}

/// Finds a provider by its ID.
pub(crate) fn find<'a>(
    providers: Option<&'a [ProviderSnapshotEntry]>,
    id: &str,
) -> Option<&'a ProviderSnapshotEntry> {
    let mut all = providers.into_iter().flatten();
    all.find(|entry| entry.provider == id)
}

impl Staged {
    /// A model of a provider, and what is usual for it. An empty `model` leaves it to the provider.
    fn of(entry: Option<&ProviderSnapshotEntry>, provider: &str, model: &str) -> Self {
        let models = entry.map(selectable).unwrap_or_default();
        let picked = Some(model).filter(|model| !model.is_empty());
        let model = picked.or(usual(&models).map(|model| &*model.id));
        let listed = models.iter().find(|one| Some(&*one.id) == model);
        let level = listed.and_then(|model| {
            let first = model.thinking_options.iter().flatten().next();
            let usual = model.default_thinking_option_id.as_ref();
            usual.or(first.map(|level| &level.id))
        });
        Self {
            number: 0,
            revision: 0,
            provider: provider.into(),
            model: model.map(Into::into),
            mode: entry.and_then(usual_mode).map(Into::into),
            thinking: level.cloned(),
            options: Options::default(),
        }
    }

    /// All of it is chosen.
    pub(crate) fn with(
        provider: &str,
        model: Option<String>,
        mode: Option<String>,
        thinking: Option<String>,
        options: Vec<(String, Value)>,
    ) -> Self {
        Self {
            number: 0,
            revision: 0,
            provider: provider.into(),
            model,
            mode,
            thinking,
            options: Options {
                seed: options.into_iter().collect(),
                ..Options::default()
            },
        }
    }

    pub(crate) fn runs(&self) -> Runs<'_> {
        Runs {
            chosen_model: self.model.as_deref(),
            chosen_thinking: self.thinking.as_deref(),
            ..Runs::default()
        }
    }

    /// The options that it has, and what is chosen.
    pub(crate) fn options(&self) -> Available {
        self.options.shown()
    }

    fn setup(&self, folder: &str, providers: Option<&[ProviderSnapshotEntry]>) -> Setup {
        let text = |id: Option<String>| id.filter(|id| !id.is_empty());
        let chosen = Chosen::of(find(providers, &self.provider), self.runs());
        let own = self.options.own();
        Setup {
            provider: self.provider.clone(),
            cwd: folder.into(),
            mode_id: text(self.mode.clone()),
            model: text(chosen.model),
            thinking_option_id: text(chosen.level),
            feature_values: None,
            provider_options: (!own.is_empty()).then(|| own.into_iter().collect()),
        }
    }

    fn change(&mut self, choice: Choice) -> bool {
        let (place, id) = match choice {
            Choice::Option(key, value) => {
                let before = self.options.edits.insert(key, value.clone());
                return before != Some(value);
            }
            Choice::Model(id) => (&mut self.model, id),
            Choice::Mode(id) => (&mut self.mode, id),
            Choice::Thinking(id) => (&mut self.thinking, id),
            Choice::Several(all) => {
                // Each of them counts, also after one that changed something.
                let changed = all.into_iter().map(|one| self.change(one));
                return changed.fold(false, |has_changed, one| has_changed | one);
            }
        };
        *place = Some(id);
        true
    }
}

pub(crate) fn usual_mode(entry: &ProviderSnapshotEntry) -> Option<&str> {
    let usual = entry.default_mode_id.as_ref().and_then(Option::as_deref);
    let first = entry.modes.iter().flatten().next();
    usual.or(first.map(|mode| &*mode.id))
}

/// What was staged when a message went.
#[derive(Debug, Clone, PartialEq)]
pub struct Sent {
    pub switch: Switch,
    number: u64,
    revision: u64,
    edits: Values,
}

/// What is staged for one agent.
#[derive(Debug, Clone, Default)]
pub struct Switching {
    staged: Option<Staged>,
    /// How many messages with another provider are on their way.
    on_way: usize,
    last: u64,
}

/// What the agent works with.
fn running_model(agent: &AgentSnapshotPayload) -> Option<&str> {
    let runs = Runs::of(agent);
    runs.model.or(runs.chosen_model)
}

impl Switching {
    /// What the user goes on with, if it is not what the agent works with anyway.
    pub fn staged(&self, agent: &AgentSnapshotPayload) -> Option<&Staged> {
        let staged = self.staged.as_ref();
        staged.filter(|staged| staged.provider != agent.provider)
    }

    fn stage(&mut self, staged: Staged) {
        self.last += 1;
        self.staged = Some(Staged {
            number: self.last,
            revision: self.last,
            ..staged
        });
    }

    /// Takes a model from the list. If it is one of the agent's own provider, the agent gets it at
    /// once, with the choice that comes back.
    pub fn pick(
        &mut self,
        agent: &AgentSnapshotPayload,
        providers: Option<&[ProviderSnapshotEntry]>,
        provider: &str,
        model: &str,
    ) -> Option<Choice> {
        // One that is on its way may change the agent's own provider.
        if provider == agent.provider && self.on_way == 0 {
            self.staged = None;
            let is_new = !model.is_empty() && running_model(agent) != Some(model);
            return is_new.then(|| Choice::Model(model.into()));
        }
        self.stage(Staged::of(find(providers, provider), provider, model));
        None
    }

    /// Stages what a message had that was taken back from the queue.
    pub fn take_back(&mut self, switch: &QueuedProviderSwitch) {
        let text = |id: &Option<Option<String>>| id.clone().flatten();
        let options = switch.provider_options.clone();
        self.stage(Staged::with(
            &switch.provider,
            text(&switch.model),
            text(&switch.mode_id),
            text(&switch.thinking_option_id),
            options.into_iter().flatten().collect(),
        ));
    }

    /// Takes a profile. As with [`Self::pick`], one of the agent's own provider counts at once, with
    /// the choice that comes back. That is missing as long as the modes are not known.
    pub fn pick_profile(
        &mut self,
        agent: &AgentSnapshotPayload,
        providers: Option<&[ProviderSnapshotEntry]>,
        profile: &AgentProfile,
    ) -> Option<Choice> {
        let provider = find(providers, profile.provider.trim());
        if profile.provider.trim() == agent.provider && self.on_way == 0 {
            self.staged = None;
            return profiles::choices(profile, provider);
        }
        self.stage(profiles::staged(profile, provider));
        None
    }

    /// Changes how the staged provider is to work.
    pub fn change(&mut self, choice: Choice) {
        if let Some(staged) = &mut self.staged
            && staged.change(choice)
        {
            self.last += 1;
            staged.revision = self.last;
        }
    }

    pub fn cancel(&mut self) {
        self.staged = None;
    }

    /// What is staged is done if the agent has that provider by now.
    pub fn follow(&mut self, agent: &AgentSnapshotPayload) {
        let staged = self.staged.as_ref();
        if self.on_way == 0 && staged.is_some_and(|staged| staged.provider == agent.provider) {
            self.staged = None;
        }
    }

    /// What to ask the daemon about the options, if it was not asked yet. Its answer goes to
    /// [`Self::told`].
    pub fn question(
        &mut self,
        agent: &AgentSnapshotPayload,
        providers: Option<&[ProviderSnapshotEntry]>,
    ) -> Option<Setup> {
        self.staged(agent)?;
        let staged = self.staged.as_mut()?;
        let setup = staged.setup(&agent.cwd, providers);
        if staged.options.asked.as_ref() == Some(&setup) {
            return None;
        }
        staged.options.asked = Some(setup.clone());
        Some(setup)
    }

    pub fn told(&mut self, setup: Setup, told: Available) {
        let options = self.staged.as_mut().map(|staged| &mut staged.options);
        // Otherwise something else was chosen since.
        if let Some(options) = options.filter(|options| options.asked.as_ref() == Some(&setup)) {
            let keys = told.controls.iter().map(|control| key(control).to_owned());
            options.drawn.extend(keys);
            options.told = Some((setup, told));
        }
    }

    /// Without a connection there is no answer, so the daemon has to be asked again.
    pub fn disconnected(&mut self) {
        if let Some(staged) = &mut self.staged {
            let told = staged.options.told.as_ref().map(|(setup, _)| setup);
            if staged.options.asked.as_ref() != told {
                staged.options.asked = None;
            }
        }
    }

    /// What goes with the next message.
    pub fn next(&self, agent: &AgentSnapshotPayload) -> Option<Sent> {
        let staged = self.staged(agent)?;
        Some(Sent {
            switch: Switch {
                provider: staged.provider.clone(),
                model: staged.model.clone(),
                mode: staged.mode.clone(),
                thinking: staged.thinking.clone(),
                options: Some(staged.options.own().into_iter().collect()),
            },
            number: staged.number,
            revision: staged.revision,
            edits: staged.options.edits.clone(),
        })
    }

    /// A message with another provider goes to the agent now, until [`Self::arrived`].
    pub fn leaves(&mut self) {
        self.on_way += 1;
    }

    pub fn arrived(&mut self) {
        self.on_way = self.on_way.saturating_sub(1);
    }

    /// The daemon has what was staged. What was chosen since stays.
    pub fn taken(&mut self, sent: &Sent) {
        let staged = self.staged.as_ref();
        if staged.is_some_and(|staged| staged.revision == sent.revision) {
            self.staged = None;
        }
    }

    /// The agent goes on with this provider. What the user chose for it since the message went is for
    /// the agent now.
    pub fn went_on(&mut self, sent: &Sent, provider: &str) -> Vec<Choice> {
        self.taken(sent);
        let Some(staged) = self.staged.take_if(|staged| staged.provider == provider) else {
            return Vec::new();
        };
        let changed = |now: Option<String>, before: &Option<String>| {
            now.filter(|now| before.as_ref() != Some(now))
        };
        let model = changed(staged.model.clone(), &sent.switch.model).map(Choice::Model);
        let mode = changed(staged.mode.clone(), &sent.switch.mode).map(Choice::Mode);
        let level = changed(staged.thinking.clone(), &sent.switch.thinking).map(Choice::Thinking);
        let (before, now) = if staged.number == sent.number {
            (sent.edits.clone(), staged.options.edits)
        } else {
            let before = sent.switch.options.iter().flatten().cloned().collect();
            (before, staged.options.own())
        };
        let options = now
            .into_iter()
            .filter(|(key, value)| before.get(key) != Some(value))
            .map(|(key, value)| Choice::Option(key, value));
        model
            .into_iter()
            .chain(mode)
            .chain(level)
            .chain(options)
            .collect()
    }

    /// Says what the next message does. Nothing while one is on its way.
    pub fn notice(
        &self,
        agent: &AgentSnapshotPayload,
        providers: Option<&[ProviderSnapshotEntry]>,
        is_working: bool,
    ) -> Option<String> {
        let staged = self.staged(agent).filter(|_| self.on_way == 0)?;
        let label = provider_label(providers, &staged.provider);
        Some(if is_working {
            format!("Will switch to {label} after this turn")
        } else {
            format!("Switching to {label} on next message")
        })
    }
}

/// What people call a provider.
pub fn provider_label<'a>(
    providers: Option<&'a [ProviderSnapshotEntry]>,
    provider: &'a str,
) -> &'a str {
    let entry = find(providers, provider);
    entry
        .and_then(|entry| entry.label.as_deref())
        .unwrap_or(provider)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::controls::{Controls, Shape};

    fn agent(provider: &str) -> AgentSnapshotPayload {
        let agent = json!({
            "id": "a", "provider": provider, "cwd": "/repo", "model": "small",
            "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z",
            "lastUserMessageAt": null, "status": "idle", "title": null, "labels": {},
            "capabilities": {
                "supportsStreaming": true, "supportsSessionPersistence": true,
                "supportsDynamicModes": true, "supportsMcpServers": true,
                "supportsReasoningStream": true, "supportsToolInvocations": true,
            },
            "currentModeId": "ask", "persistence": null, "pendingPermissions": [],
            "availableModes": [{ "id": "ask", "label": "Ask" }],
        });
        serde_json::from_value(agent).unwrap()
    }

    fn providers() -> Vec<ProviderSnapshotEntry> {
        let entries = json!([
            { "provider": "own", "status": "ready", "models": [
                { "provider": "own", "id": "small", "label": "Small" },
                { "provider": "own", "id": "large", "label": "Large" },
            ] },
            {
                "provider": "other", "label": "The Other", "status": "ready",
                "defaultModeId": "build",
                "modes": [{ "id": "plan", "label": "Plan" }, { "id": "build", "label": "Build" }],
                "models": [
                    { "provider": "other", "id": "x", "label": "X" },
                    {
                        "provider": "other", "id": "y", "label": "Y", "isDefault": true,
                        "thinkingOptions": [
                            { "id": "low", "label": "Low" }, { "id": "high", "label": "High" },
                        ],
                    },
                ],
            },
            { "provider": "off", "status": "ready", "enabled": false },
            { "provider": "gone", "status": "unavailable" },
        ]);
        serde_json::from_value(entries).unwrap()
    }

    fn staged(model: &str) -> Switching {
        let mut own = Switching::default();
        let choice = own.pick(&agent("own"), Some(&providers()), "other", model);
        assert_eq!(choice, None);
        own
    }

    fn told(keys: &[&str], options: &Value) -> Available {
        let control = |key: &&str| {
            let control = json!({ "type": "toggle", "key": key, "label": key });
            serde_json::from_value(control).unwrap()
        };
        Available {
            controls: keys.iter().map(control).collect(),
            options: serde_json::from_value(options.clone()).unwrap(),
        }
    }

    fn option(key: &str, value: impl Into<Value>) -> Choice {
        Choice::Option(key.into(), value.into())
    }

    fn sent(own: &Switching) -> Sent {
        own.next(&agent("own")).expect("something is staged")
    }

    /// Asks for the options, and hears them.
    fn hear(own: &mut Switching, answer: Available) -> Setup {
        let setup = own.question(&agent("own"), Some(&providers()));
        let setup = setup.expect("something to ask");
        own.told(setup.clone(), answer);
        setup
    }

    #[test]
    fn a_model_of_another_provider_brings_what_is_usual_there() {
        let switch = sent(&staged("")).switch;
        assert_eq!(switch.provider, "other");
        assert_eq!(switch.model.as_deref(), Some("y"));
        assert_eq!(switch.mode.as_deref(), Some("build"));
        assert_eq!(switch.thinking.as_deref(), Some("low"));
        assert_eq!(switch.options, Some(vec![]));
        let switch = sent(&staged("x")).switch;
        assert_eq!(switch.model.as_deref(), Some("x"));
        assert_eq!(switch.thinking, None);
    }

    #[test]
    fn an_own_model_counts_at_once() {
        let mut own = staged("x");
        let agent = agent("own");
        let large = own.pick(&agent, None, "own", "large");
        assert_eq!(large, Some(Choice::Model("large".into())));
        assert_eq!(own.next(&agent), None);
        assert_eq!(own.pick(&agent, None, "own", "small"), None);
    }

    #[test]
    fn the_controls_show_what_is_staged() {
        let (agent, providers) = (agent("own"), providers());
        let mut own = staged("y");
        own.change(Choice::Mode("plan".into()));
        own.change(Choice::Thinking("high".into()));
        hear(&mut own, told(&["fast"], &json!({ "fast": true })));
        let staged = own.staged(&agent).unwrap();
        let shown = Controls::staged(staged, Some(&providers));
        assert_eq!(
            (&*shown.model, shown.chosen.level_name()),
            ("Y", Some("High"))
        );
        assert_eq!(shown.mode().unwrap().label, "Plan");
        assert_eq!((shown.modes.len(), &*shown.models.provider), (2, "other"));
        let ids: Vec<_> = shown.models.providers.iter().map(|one| &*one.id).collect();
        assert_eq!(ids, ["own", "other"]);
        assert!(matches!(&shown.options[..], [Shape::Toggle(fast)] if fast.is_on));
        let live = Controls::of(&agent, Some(&providers), true);
        assert_eq!((live.models.providers.len(), &*live.model), (2, "Small"));
        let old = Controls::of(&agent, Some(&providers), false);
        assert_eq!(old.models.providers.len(), 1);
    }

    #[test]
    fn the_daemon_is_asked_for_the_options_once() {
        let mut own = staged("y");
        let setup = hear(&mut own, told(&["fast"], &json!({ "fast": false })));
        assert_eq!((&*setup.cwd, setup.model.as_deref()), ("/repo", Some("y")));
        assert_eq!(setup.provider_options, None);
        assert_eq!(own.question(&agent("own"), Some(&providers())), None);

        // A choice shows before the next answer.
        own.change(option("fast", true));
        let next = own.question(&agent("own"), Some(&providers())).unwrap();
        assert!(next.provider_options.is_some());
        let shown = own.staged(&agent("own")).unwrap().options();
        assert_eq!(shown.options["fast"], json!(true));
        // An answer that is late does not count.
        own.told(setup, told(&[], &json!({})));
        assert_eq!(own.staged(&agent("own")).unwrap().options(), shown);

        own.disconnected();
        assert_eq!(own.question(&agent("own"), Some(&providers())), Some(next));
    }

    #[test]
    fn an_option_waits_while_there_is_no_control_for_it() {
        let mut own = staged("y");
        hear(&mut own, told(&["fast"], &json!({})));
        own.change(option("fast", true));
        own.change(option("hidden", 1));
        hear(&mut own, told(&[], &json!({})));
        let only_hidden = Some(vec![("hidden".to_owned(), json!(1))]);
        assert_eq!(sent(&own).switch.options, only_hidden);
        hear(&mut own, told(&["fast"], &json!({})));
        assert_eq!(sent(&own).switch.options.unwrap().len(), 2);
        own.change(option("fast", Value::Null));
        assert_eq!(sent(&own).switch.options, only_hidden);
    }

    #[test]
    fn what_was_sent_goes_unless_something_was_chosen_since() {
        let mut own = staged("y");
        let first = sent(&own);
        own.taken(&first);
        assert_eq!(own.next(&agent("own")), None);

        let mut own = staged("y");
        let first = sent(&own);
        own.change(Choice::Mode("plan".into()));
        own.taken(&first);
        assert_eq!(sent(&own).switch.mode.as_deref(), Some("plan"));
    }

    #[test]
    fn what_was_chosen_on_the_way_is_for_the_agent() {
        let mut own = staged("y");
        own.change(option("slow", true));
        let first = sent(&own);
        own.leaves();
        own.change(Choice::Thinking("high".into()));
        own.change(option("fast", true));
        let rest = own.went_on(&first, "other");
        own.arrived();
        let high = Choice::Thinking("high".into());
        assert_eq!(rest, [high, option("fast", true)]);
        assert_eq!(own.next(&agent("own")), None);
    }

    #[test]
    fn the_way_back_can_be_chosen_while_a_message_is_on_its_way() {
        let mut own = staged("y");
        let first = sent(&own);
        own.leaves();
        assert_eq!(
            own.pick(&agent("own"), Some(&providers()), "own", "large"),
            None
        );
        own.follow(&agent("own"));
        assert!(own.went_on(&first, "other").is_empty());
        own.arrived();
        let back = own.next(&agent("other")).unwrap().switch;
        assert_eq!(
            (&*back.provider, back.model.as_deref()),
            ("own", Some("large"))
        );
        own.follow(&agent("own"));
        assert_eq!(own.next(&agent("other")), None);
    }

    #[test]
    fn a_message_from_the_queue_brings_its_provider_back() {
        let switch = json!({
            "provider": "other", "model": "x", "modeId": null, "providerOptions": { "fast": true },
        });
        let mut own = Switching::default();
        own.take_back(&serde_json::from_value(switch).unwrap());
        let switch = sent(&own).switch;
        assert_eq!((switch.model.as_deref(), switch.mode), (Some("x"), None));
        assert_eq!(switch.options, Some(vec![("fast".into(), json!(true))]));
    }

    #[test]
    fn it_says_what_the_next_message_does() {
        let (agent, providers) = (agent("own"), providers());
        let mut own = staged("y");
        let says = |own: &Switching, is_working| own.notice(&agent, Some(&providers), is_working);
        let next = "Switching to The Other on next message";
        assert_eq!(says(&own, false).as_deref(), Some(next));
        let after = "Will switch to The Other after this turn";
        assert_eq!(says(&own, true).as_deref(), Some(after));
        own.leaves();
        assert_eq!(says(&own, false), None);
        own.arrived();
        own.cancel();
        assert_eq!(says(&own, false), None);
    }

    #[test]
    fn a_profile_of_another_provider_is_staged_as_it_is() {
        let profile = |more: Value| {
            let mut kept = json!({ "id": "p", "name": "Mine", "provider": "other" });
            let more = more.as_object().unwrap().clone();
            kept.as_object_mut().unwrap().extend(more);
            serde_json::from_value::<AgentProfile>(kept).unwrap()
        };
        let staged = |more: Value| {
            let mut own = Switching::default();
            let choice = own.pick_profile(&agent("own"), Some(&providers()), &profile(more));
            assert_eq!(choice, None);
            sent(&own).switch
        };
        let full = staged(json!({
            "model": "y", "modeId": "plan", "thinkingOptionId": "high", "options": { "fast": true },
        }));
        let chosen = [&full.model, &full.mode, &full.thinking].map(Option::as_deref);
        assert_eq!(chosen, [Some("y"), Some("plan"), Some("high")]);
        assert_eq!(full.options, Some(vec![("fast".into(), json!(true))]));
        // As in Paseo, nothing usual takes the place of what it leaves open, but for the mode.
        let open = staged(json!({ "modeId": "gone" }));
        let chosen = [&open.model, &open.mode, &open.thinking].map(Option::as_deref);
        assert_eq!(chosen, [Some(""), Some("build"), Some("")]);
    }

    #[test]
    fn a_profile_of_the_own_provider_counts_at_once() {
        let own_modes = json!([{
            "provider": "own", "status": "ready", "modes": [{ "id": "ask", "label": "Ask" }],
        }]);
        let known: Vec<ProviderSnapshotEntry> = serde_json::from_value(own_modes).unwrap();
        let profile = json!({ "id": "p", "name": "Mine", "provider": "own", "modeId": "ask" });
        let profile: AgentProfile = serde_json::from_value(profile).unwrap();
        let mut own = staged("x");
        let choice = own.pick_profile(&agent("own"), Some(&known), &profile);
        let ask = Choice::Mode("ask".into());
        assert_eq!(choice, Some(Choice::Several(vec![ask])));
        assert_eq!(own.next(&agent("own")), None);
    }
}
