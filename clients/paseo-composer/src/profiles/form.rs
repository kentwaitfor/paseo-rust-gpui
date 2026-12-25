//! The form in which the user makes or changes a profile.

use paseo_client::providers::Catalog;
use paseo_protocol::{AgentOptionChoice, AgentOptionControl, AgentProfile, ProviderSnapshotEntry};
use serde_json::Value;

use super::{Glyph, Hue, Look, usual_level};
use crate::controls::models::{Model, selectable, usual};
use crate::controls::{Shape, mode_label, shapes, thinking_label};
use crate::own_options::{Available, Options, Setup, Values};
use crate::switching::{find, usual_mode};

/// Profiles count in all folders, so the daemon looks at them from its home folder.
const HOME: &str = "~";

/// What a profile is made of. Empty where nothing is chosen.
#[derive(Debug, Clone, Default, PartialEq)]
struct Draft {
    name: String,
    /// As the daemon keeps them. A newer app can have others.
    icon: String,
    color: String,
    provider: String,
    model: String,
    mode: String,
    thinking: String,
    system_prompt: String,
    notes: String,
}

/// Something that the user can choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}

/// What there is to choose from, and what is chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Field {
    pub choices: Vec<Choice>,
    pub chosen: Option<String>,
}

impl Field {
    fn new(chosen: &str, choices: Vec<Choice>) -> Self {
        let chosen = Some(chosen.to_owned()).filter(|id| !id.is_empty());
        Self { choices, chosen }
    }

    /// Something chosen needs a place, also if there is nothing else to choose.
    pub fn is_shown(&self) -> bool {
        self.chosen.is_some() || !self.choices.is_empty()
    }

    /// What the provider does not know any more shows as its ID.
    pub fn label(&self) -> Option<&str> {
        let id = self.chosen.as_ref()?;
        let known = self.choices.iter().find(|choice| choice.id == *id);
        Some(known.map_or(id, |choice| &choice.label))
    }

    /// Whether all choices fit beside each other.
    pub fn is_short(&self) -> bool {
        let is_short = |choice: &Choice| choice.label.trim().chars().count() <= 12;
        (2..=4).contains(&self.choices.len()) && self.choices.iter().all(is_short)
    }
}

/// An option of the provider.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub key: String,
    pub label: String,
    pub description: Option<String>,
    pub value: RowValue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RowValue {
    Toggle(bool),
    Select {
        chosen: String,
        choices: Vec<AgentOptionChoice>,
    },
}

#[derive(Debug, Clone)]
pub struct Form {
    is_new: bool,
    providers: Option<Catalog>,
    draft: Draft,
    options: Options,
    /// The name that came with the model, as long as the user has not written another one.
    suggested: Option<String>,
    /// What there was before the user changed anything.
    before: (Draft, Values),
    is_touched: bool,
    revision: u32,
}

fn text(text: Option<&String>) -> String {
    text.cloned().unwrap_or_default()
}

fn some(text: &str) -> Option<String> {
    Some(text.to_owned()).filter(|text| !text.is_empty())
}

/// The model that the provider takes if none is chosen.
fn effective<'a>(models: &[&'a Model], id: &str) -> Option<&'a Model> {
    match id.trim() {
        "" => usual(models),
        id => models.iter().find(|model| model.id == id).copied(),
    }
}

impl Form {
    /// `providers` are those of the daemon itself, for no folder. `None` until they came.
    pub fn add(providers: Option<Catalog>) -> Self {
        Self::open(true, Draft::default(), Values::new(), providers)
    }

    pub fn edit(kept: &AgentProfile, providers: Option<Catalog>) -> Self {
        let draft = Draft {
            name: kept.name.clone(),
            icon: text(kept.icon.as_ref()),
            color: text(kept.color.as_ref()),
            provider: kept.provider.clone(),
            model: text(kept.model.as_ref()),
            mode: text(kept.mode_id.as_ref()),
            thinking: text(kept.thinking_option_id.as_ref()),
            system_prompt: text(kept.system_prompt.as_ref()),
            notes: text(kept.notes.as_ref()),
        };
        let options = kept.options.iter().flatten();
        let options = options.map(|(key, value)| (key.clone(), value.clone()));
        Self::open(false, draft, options.collect(), providers)
    }

    fn open(is_new: bool, draft: Draft, options: Values, providers: Option<Catalog>) -> Self {
        let mut form = Self {
            is_new,
            providers,
            draft,
            options: Options::of_profile(options),
            suggested: None,
            before: Default::default(),
            is_touched: false,
            revision: 0,
        };
        form.settle();
        form
    }

    pub fn is_new(&self) -> bool {
        self.is_new
    }

    /// Takes over what the daemon says of its providers. What the user chose stays.
    pub fn follow(&mut self, providers: Catalog) {
        self.providers = Some(providers);
        self.settle();
    }

    fn entry(&self) -> Option<&ProviderSnapshotEntry> {
        find(self.providers.as_deref(), &self.draft.provider)
    }

    fn models(&self) -> Vec<&Model> {
        self.entry().map(selectable).unwrap_or_default()
    }

    fn model(&self) -> Option<&Model> {
        effective(&self.models(), &self.draft.model)
    }

    /// Whatever is not chosen becomes what is usual, so a profile means the same on every host.
    fn settle(&mut self) {
        if self.draft.model.is_empty() {
            self.draft.model = usual(&self.models()).map_or_else(String::new, |one| one.id.clone());
        }
        if self.draft.mode.is_empty() {
            let mode = self.entry().and_then(usual_mode);
            self.draft.mode = mode.unwrap_or_default().into();
        }
        if self.draft.thinking.is_empty() {
            let level = self.model().and_then(usual_level);
            self.draft.thinking = level.unwrap_or_default().into();
        }
        if !self.is_touched {
            self.before = self.now();
        }
    }

    /// What would be kept.
    fn now(&self) -> (Draft, Values) {
        let mut draft = self.draft.clone();
        for text in [&mut draft.name, &mut draft.system_prompt, &mut draft.notes] {
            *text = text.trim().into();
        }
        (draft, self.options.own())
    }

    /// Everything that the user does goes through here.
    fn change(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.now();
        self.is_touched = true;
        change(self);
        self.settle();
        if self.now() != before {
            self.revision += 1;
        }
    }

    /// Whether closing the form loses something.
    pub fn is_changed(&self) -> bool {
        self.now() != self.before
    }

    /// Goes up with each change by the user, so that a question about one draft is not taken for
    /// one about a later draft.
    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn name(&self) -> &str {
        &self.draft.name
    }

    pub fn set_name(&mut self, name: &str) {
        self.change(|form| {
            form.suggested.take_if(|suggested| suggested != name);
            form.draft.name = name.into();
        });
    }

    pub fn system_prompt(&self) -> &str {
        &self.draft.system_prompt
    }

    pub fn set_system_prompt(&mut self, text: &str) {
        self.change(|form| form.draft.system_prompt = text.into());
    }

    pub fn notes(&self) -> &str {
        &self.draft.notes
    }

    pub fn set_notes(&mut self, text: &str) {
        self.change(|form| form.draft.notes = text.into());
    }

    pub fn look(&self) -> Look {
        Look {
            glyph: Glyph::of(Some(&self.draft.icon)),
            hue: Hue::of(Some(&self.draft.color)),
        }
    }

    /// `None` is the icon of the provider.
    pub fn set_glyph(&mut self, glyph: Option<Glyph>) {
        self.change(|form| form.draft.icon = glyph.map_or("", Glyph::key).into());
    }

    pub fn set_hue(&mut self, hue: Option<Hue>) {
        self.change(|form| form.draft.color = hue.map_or("", Hue::key).into());
    }

    /// Empty until one is chosen.
    pub fn provider(&self) -> &str {
        &self.draft.provider
    }

    pub fn provider_label(&self) -> Option<&str> {
        let label = self.entry().and_then(|entry| entry.label.as_deref());
        let label = label.unwrap_or(&self.draft.provider);
        Some(label).filter(|label| !label.is_empty())
    }

    pub fn model_id(&self) -> &str {
        &self.draft.model
    }

    pub fn model_label(&self) -> Option<&str> {
        let id = Some(&*self.draft.model).filter(|id| !id.is_empty())?;
        let models = self.models();
        let known = models.iter().find(|model| model.id == id);
        Some(known.map_or(id, |model| &model.label))
    }

    /// An empty `model` is whatever is usual for the provider.
    pub fn pick_model(&mut self, provider: &str, model: &str) {
        if self.draft.provider == provider && self.draft.model == model {
            return;
        }
        self.change(|form| form.go_to(provider, model));
    }

    fn go_to(&mut self, provider: &str, model: &str) {
        if self.draft.provider == provider {
            self.draft.model = model.into();
            let levels = self.model().and_then(|own| own.thinking_options.as_deref());
            let mut levels = levels.unwrap_or_default().iter();
            if !levels.any(|level| level.id == self.draft.thinking) {
                self.draft.thinking.clear();
            }
        } else {
            // Nothing of one provider means anything to another one.
            self.draft.provider = provider.into();
            self.draft.model = model.into();
            self.draft.mode.clear();
            self.draft.thinking.clear();
            self.options = Options::of_profile(Values::new());
        }
        let suggested = if model.is_empty() {
            self.provider_label()
        } else {
            self.model_label()
        };
        let suggested = suggested.unwrap_or_default().to_owned();
        let is_own = self.suggested.as_ref() == Some(&self.draft.name);
        if self.is_new && (is_own || self.draft.name.trim().is_empty()) {
            self.draft.name.clone_from(&suggested);
            self.suggested = Some(suggested);
        }
    }

    pub fn mode(&self) -> Field {
        let modes = self.entry().and_then(|entry| entry.modes.as_deref());
        let modes = modes.unwrap_or_default().iter().map(|mode| Choice {
            id: mode.id.clone(),
            label: mode_label(&mode.id, Some(&mode.label)),
            description: mode.description.clone(),
        });
        Field::new(&self.draft.mode, modes.collect())
    }

    pub fn set_mode(&mut self, id: &str) {
        self.change(|form| form.draft.mode = id.into());
    }

    pub fn thinking(&self) -> Field {
        let levels = self.model().and_then(|own| own.thinking_options.as_deref());
        let levels = levels.unwrap_or_default().iter().map(|level| Choice {
            id: level.id.clone(),
            label: thinking_label(&level.id, Some(&level.label)),
            description: level.description.clone(),
        });
        Field::new(&self.draft.thinking, levels.collect())
    }

    pub fn set_thinking(&mut self, id: &str) {
        self.change(|form| form.draft.thinking = id.into());
    }

    /// The last ones that the daemon told stay while it is asked again.
    pub fn options(&self) -> Vec<Row> {
        let told = self.options.shown();
        let shapes = shapes(&told.controls, |key| told.options.get(key));
        let rows = told.controls.iter().zip(shapes);
        rows.map(|(control, shape)| Row {
            key: shape.key().into(),
            description: match control {
                AgentOptionControl::Toggle(control) => control.description.clone(),
                AgentOptionControl::Select(control) => control.description.clone(),
            },
            label: match &shape {
                Shape::Toggle(option) => option.label.clone(),
                Shape::Select(option) => option.label.clone(),
            },
            value: match shape {
                Shape::Toggle(option) => RowValue::Toggle(option.is_on),
                Shape::Select(option) => RowValue::Select {
                    chosen: option
                        .chosen
                        .or_else(|| Some(option.choices.first()?.value.clone()))
                        .unwrap_or_default(),
                    choices: option.choices,
                },
            },
        })
        .collect()
    }

    pub fn set_option(&mut self, key: &str, value: Value) {
        self.change(|form| {
            form.options.edit(key.into(), value);
        });
    }

    fn setup(&self) -> Option<Setup> {
        let draft = &self.draft;
        let provider = some(&draft.provider)?;
        Some(self.options.setup(Setup {
            provider,
            cwd: HOME.into(),
            mode_id: some(&draft.mode),
            model: some(&draft.model),
            thinking_option_id: some(&draft.thinking),
            feature_values: None,
            provider_options: None,
        }))
    }

    /// Whether the options are not known yet for what is chosen now.
    pub fn is_waiting(&self) -> bool {
        self.setup().is_some_and(|setup| !self.options.has(&setup))
    }

    /// What to ask the daemon now, if anything.
    pub fn question(&mut self) -> Option<Setup> {
        let setup = self.setup()?;
        self.options.question(setup)
    }

    pub fn told(&mut self, setup: Setup, told: Available) {
        // Otherwise the user chose something else since.
        if self.setup().as_ref() == Some(&setup) {
            self.options.told(setup, told);
            self.settle();
        }
    }

    /// The daemon can't say which options there are.
    pub fn failed(&mut self, setup: Setup) {
        if self.setup().as_ref() == Some(&setup) {
            self.options.failed(setup);
            self.settle();
        }
    }

    /// Whatever the daemon was asked has to be asked again.
    pub fn disconnected(&mut self) {
        self.options.disconnected();
    }

    /// What is there without opening the rest of the form.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        let (mode, thinking) = (self.mode(), self.thinking());
        parts.extend(mode.label().map(ToOwned::to_owned));
        parts.extend(thinking.label().map(ToOwned::to_owned));
        let count = self.options.shown().controls.len();
        parts.extend(super::features(count));
        let has_prompt = !self.draft.system_prompt.trim().is_empty();
        if has_prompt {
            parts.push(super::SYSTEM_PROMPT.into());
        }
        let has_rest = mode.is_shown() || thinking.is_shown() || count > 0;
        if !has_prompt && self.draft.notes.trim().is_empty() && has_rest {
            parts.push("Add a note".into());
        }
        parts.join(" · ")
    }

    pub fn is_complete(&self) -> bool {
        !self.draft.name.trim().is_empty() && !self.draft.provider.is_empty()
    }

    /// The whole profile, as it takes the place of the one before. `None` if it is not complete.
    pub fn profile(&self, id: String) -> Option<AgentProfile> {
        if !self.is_complete() {
            return None;
        }
        let (draft, options) = self.now();
        Some(AgentProfile {
            id,
            name: draft.name,
            icon: some(&draft.icon),
            color: some(&draft.color),
            provider: draft.provider,
            model: some(&draft.model),
            mode_id: some(&draft.mode),
            thinking_option_id: some(&draft.thinking),
            feature_values: None,
            // The daemon takes these for those of an older app if they are missing, and keeps its own.
            options: Some(options.into_iter().collect()),
            system_prompt: Some(draft.system_prompt),
            notes: some(&draft.notes),
            extra: Default::default(),
        })
    }
}

/// These are Paseo's own cases, but for those of the summary and the look.
#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn providers() -> Catalog {
        let level = |id: &str, label: &str| json!({ "id": id, "label": label });
        let entries = json!([
            {
                "provider": "claude", "status": "ready", "enabled": true, "label": "Claude Code",
                "defaultModeId": "plan",
                "modes": [
                    { "id": "plan", "label": "Plan" },
                    { "id": "accept-edits", "label": "Accept edits" },
                ],
                "models": [
                    {
                        "provider": "claude", "id": "opus", "label": "Opus 5", "isDefault": true,
                        "thinkingOptions": [
                            level("think", "Think"), level("think-hard", "Think hard"),
                        ],
                    },
                    {
                        "provider": "claude", "id": "haiku", "label": "Haiku 4.5",
                        "thinkingOptions": [level("think", "Think")],
                    },
                ],
            },
            {
                "provider": "codex", "status": "ready", "enabled": true, "label": "Codex",
                "modes": [{ "id": "read-only", "label": "Read only" }],
                "models": [
                    { "provider": "codex", "id": "gpt", "label": "GPT", "isDefault": true },
                ],
            },
        ]);
        let entries: Vec<ProviderSnapshotEntry> = serde_json::from_value(entries).unwrap();
        entries.into()
    }

    fn kept(more: Value) -> AgentProfile {
        let mut kept = json!({ "id": "one", "name": "UI work", "provider": "claude" });
        let more = more.as_object().unwrap().clone();
        kept.as_object_mut().unwrap().extend(more);
        serde_json::from_value(kept).unwrap()
    }

    fn edit(more: Value) -> Form {
        Form::edit(&kept(more), Some(providers()))
    }

    fn fast(is_on: bool) -> Available {
        let control = json!({ "type": "toggle", "key": "fast_mode", "label": "Fast" });
        Available {
            controls: vec![serde_json::from_value(control).unwrap()],
            options: [("fast_mode".to_owned(), json!(is_on))].into(),
        }
    }

    fn answer(form: &mut Form, told: Available) {
        let setup = form.question().expect("a question");
        form.told(setup, told);
    }

    /// The options that would be kept.
    fn options(form: &Form) -> Value {
        json!(form.profile("one".into()).unwrap().options)
    }

    /// A new profile with a toggle of the first model on.
    fn toggled() -> Form {
        let mut form = Form::add(Some(providers()));
        form.pick_model("claude", "opus");
        answer(&mut form, fast(false));
        form.set_option("fast_mode", json!(true));
        answer(&mut form, fast(true));
        form
    }

    #[test]
    fn a_new_profile_begins_empty() {
        let mut form = Form::add(Some(providers()));
        assert_eq!((form.name(), form.provider()), ("", ""));
        assert!(!form.is_complete() && !form.is_changed());
        assert_eq!(form.profile("new".into()), None);
        assert!(!form.mode().is_shown() && !form.thinking().is_shown());
        assert_eq!(form.question(), None);
        assert!(!form.is_waiting());
        form.set_name("  ");
        form.pick_model("claude", "opus");
        form.set_name("  ");
        assert!(!form.is_complete(), "it needs a name");
    }

    #[test]
    fn a_model_brings_what_is_usual_and_its_name() {
        let mut form = Form::add(Some(providers()));
        form.pick_model("claude", "opus");
        assert_eq!(form.name(), "Opus 5");
        assert_eq!(form.mode().label(), Some("Plan"));
        assert_eq!(form.thinking().label(), Some("Think"));
        form.pick_model("codex", "gpt");
        assert_eq!(form.name(), "GPT", "nobody wrote another name");
        assert_eq!(form.mode().chosen.as_deref(), Some("read-only"));
        assert!(!form.thinking().is_shown());
        form.set_name("Mine");
        form.pick_model("claude", "haiku");
        assert_eq!(form.name(), "Mine");
        let mut form = edit(json!({ "name": "" }));
        form.pick_model("codex", "gpt");
        assert_eq!(form.name(), "", "only a new profile gets one");
    }

    #[test]
    fn a_level_stays_if_the_next_model_has_it() {
        let mut form = edit(json!({ "model": "opus", "thinkingOptionId": "think-hard" }));
        form.pick_model("claude", "haiku");
        assert_eq!(form.thinking().chosen.as_deref(), Some("think"));
        form.pick_model("claude", "opus");
        assert_eq!(form.thinking().chosen.as_deref(), Some("think"));
    }

    #[test]
    fn what_is_kept_shows_before_the_providers_come() {
        let more = json!({ "model": "opus", "modeId": "acceptAll", "thinkingOptionId": "old" });
        let mut form = Form::edit(&kept(more), None);
        assert_eq!(form.provider_label(), Some("claude"));
        assert_eq!(form.model_label(), Some("opus"));
        form.follow(providers());
        assert_eq!(form.provider_label(), Some("Claude Code"));
        assert_eq!(form.model_label(), Some("Opus 5"));
        assert_eq!(form.mode().label(), Some("acceptAll"));
        assert_eq!(form.thinking().label(), Some("old"));
        assert!(!form.is_changed());
    }

    #[test]
    fn what_is_usual_is_no_change_until_the_user_makes_one() {
        let mut form = Form::edit(&kept(json!({})), None);
        form.follow(providers());
        assert_eq!(form.model_label(), Some("Opus 5"));
        assert!(!form.is_changed());
        let before = form.revision();
        form.set_notes("Use it");
        assert!(form.is_changed() && form.revision() > before);
        form.set_notes("  ");
        assert!(!form.is_changed(), "blanks around a text do not count");
    }

    #[test]
    fn a_kept_profile_has_all_but_blank_texts() {
        let mut form = edit(json!({ "systemPrompt": "Old", "notes": "Old", "icon": "bug" }));
        form.set_name(" UI ");
        form.set_system_prompt(" ");
        form.set_notes(" ");
        form.set_glyph(None);
        form.set_hue(Some(Hue::Sky));
        let expected = json!({
            "id": "one", "name": "UI", "color": "sky", "provider": "claude", "model": "opus",
            "modeId": "plan", "thinkingOptionId": "think", "options": {}, "systemPrompt": "",
        });
        assert_eq!(json!(form.profile("one".into()).unwrap()), expected);
    }

    #[test]
    fn an_icon_of_a_newer_app_stays() {
        let mut form = edit(json!({ "icon": "from-tomorrow" }));
        form.set_hue(Some(Hue::Red));
        let kept = form.profile("one".into()).unwrap();
        assert_eq!(kept.icon.as_deref(), Some("from-tomorrow"));
        assert_eq!(form.look().glyph, None);
    }

    #[test]
    fn the_daemon_is_asked_for_each_choice() {
        let mut form = edit(json!({ "options": { "own": 1 } }));
        let setup = form.question().unwrap();
        let expected = json!({
            "provider": "claude", "cwd": "~", "modeId": "plan", "model": "opus",
            "thinkingOptionId": "think", "providerOptions": { "own": 1 },
        });
        assert_eq!(json!(setup), expected);
        assert!(form.is_waiting());
        assert_eq!(form.question(), None);
        form.set_mode("accept-edits");
        form.told(setup, fast(true));
        assert!(form.options().is_empty(), "that was for another mode");
        answer(&mut form, fast(true));
        assert!(!form.is_waiting());
        assert_eq!(form.options()[0].value, RowValue::Toggle(true));
        assert_eq!(options(&form), json!({ "own": 1 }), "no control has it");
    }

    #[test]
    fn options_stay_on_screen_while_another_model_is_asked() {
        let mut form = toggled();
        form.pick_model("claude", "haiku");
        assert!(form.is_waiting());
        assert_eq!(form.options()[0].value, RowValue::Toggle(true));
        form.pick_model("codex", "gpt");
        assert!(form.options().is_empty());
        assert_eq!(options(&form), json!({}));
    }

    #[test]
    fn an_option_goes_with_the_model_that_has_it() {
        let mut form = toggled();
        assert_eq!(options(&form), json!({ "fast_mode": true }));
        form.pick_model("claude", "haiku");
        answer(&mut form, Available::default());
        assert_eq!(options(&form), json!({}));
        form.pick_model("claude", "opus");
        answer(&mut form, fast(false));
        assert_eq!(options(&form), json!({ "fast_mode": true }));
    }

    #[test]
    fn so_does_one_that_the_profile_came_with() {
        let mut form = edit(json!({ "model": "opus", "options": { "fast_mode": true, "own": 1 } }));
        answer(&mut form, fast(true));
        form.pick_model("claude", "haiku");
        answer(&mut form, Available::default());
        assert_eq!(options(&form), json!({ "own": 1 }));
    }

    #[test]
    fn no_option_is_lost_if_the_daemon_fails() {
        let mut form = toggled();
        form.pick_model("claude", "haiku");
        let setup = form.question().unwrap();
        form.failed(setup);
        assert!(!form.is_waiting() && form.options().is_empty());
        assert_eq!(options(&form), json!({ "fast_mode": true }));
    }

    #[test]
    fn the_summary_names_what_is_behind_it() {
        let mut form = toggled();
        assert_eq!(form.summary(), "Plan · Think · 1 feature · Add a note");
        form.set_system_prompt("Be good");
        assert_eq!(form.summary(), "Plan · Think · 1 feature · System prompt");
        assert_eq!(Form::add(None).summary(), "");
    }

    #[test]
    fn a_few_short_names_fit_beside_each_other() {
        let field = |labels: &[&str]| {
            let choices = labels.iter().map(|label| Choice {
                id: (*label).into(),
                label: (*label).into(),
                description: None,
            });
            Field::new("", choices.collect())
        };
        assert!(field(&["Low", "High"]).is_short());
        assert!(!field(&["Low"]).is_short());
        assert!(!field(&["1", "2", "3", "4", "5"]).is_short());
        assert!(!field(&["Low", "Thirteen long"]).is_short());
    }
}
