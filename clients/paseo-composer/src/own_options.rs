//! The options of a provider that no agent has yet.

use std::collections::{BTreeMap, BTreeSet};

use paseo_protocol::{AgentOptionControl, ListProviderFeaturesRequestMessageDraftConfig};
use serde_json::Value;

/// How the user wants a provider to work. The daemon says which options it has then.
pub type Setup = ListProviderFeaturesRequestMessageDraftConfig;

pub(crate) type Values = BTreeMap<String, Value>;

/// What the daemon says to a [`Setup`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Available {
    pub controls: Vec<AgentOptionControl>,
    pub options: BTreeMap<String, Value>,
}

/// Only the daemon knows what they mean, so it gets all of them, and what it answers is shown.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Options {
    /// What there was at the start, such as that of a message that was taken back from the queue.
    seed: Values,
    /// Whether what it starts with goes too if a model has no control for it.
    loses_seed: bool,
    /// What the user chose last for this provider.
    remembered: Values,
    /// What the user chose since. Null takes an option back.
    edits: Values,
    asked: Option<Setup>,
    told: Option<(Setup, Available)>,
    /// The keys of all controls that there were so far.
    drawn: BTreeSet<String>,
    /// The keys of the controls that the daemon told last. They stay if it fails to tell more.
    drawn_last: BTreeSet<String>,
}

fn without_nulls(values: Values) -> Values {
    let is_there = |(_, value): &(String, Value)| !value.is_null();
    values.into_iter().filter(is_there).collect()
}

fn key(control: &AgentOptionControl) -> &str {
    match control {
        AgentOptionControl::Toggle(control) => &control.key,
        AgentOptionControl::Select(control) => &control.key,
    }
}

/// The provider can have changed since the user chose the value.
fn fits(control: &AgentOptionControl, value: &Value) -> bool {
    match control {
        AgentOptionControl::Toggle(_) => value.is_boolean(),
        AgentOptionControl::Select(_) => value.as_str().is_some_and(|text| !text.is_empty()),
    }
}

impl Options {
    pub(crate) fn new(seed: Values) -> Self {
        Self {
            seed,
            ..Self::default()
        }
    }

    /// Those of a profile.
    pub(crate) fn of_profile(seed: Values) -> Self {
        Self {
            loses_seed: true,
            ..Self::new(seed)
        }
    }

    /// Starts over with other options. What the daemon told of the same provider stays.
    pub(crate) fn start_over(&mut self, seed: Values) {
        self.seed = seed;
        self.edits.clear();
    }

    pub(crate) fn edits(&self) -> &Values {
        &self.edits
    }

    /// False if it was so before.
    pub(crate) fn edit(&mut self, key: String, value: Value) -> bool {
        self.edits.insert(key, value.clone()) != Some(value)
    }

    pub(crate) fn remember(&mut self, remembered: Values) {
        self.remembered = remembered;
    }

    fn controls(&self) -> &[AgentOptionControl] {
        self.told.as_ref().map_or(&[], |(_, told)| &told.controls)
    }

    /// What goes to the daemon. A choice for a control that another model does not have waits until
    /// there is such a control again, and one that is only remembered waits for the first.
    pub(crate) fn own(&self) -> Values {
        let applies = |key: &str| !self.drawn.contains(key) || self.drawn_last.contains(key);
        let edits = self.edits.iter().filter(|(key, _)| applies(key));
        let remembered = self.controls().iter().filter_map(|control| {
            let (key, value) = self.remembered.get_key_value(key(control))?;
            let counts = !self.seed.contains_key(key) && fits(control, value);
            counts.then_some((key, value))
        });
        let mut own = self.seed.clone();
        if self.loses_seed {
            own.retain(|key, _| applies(key));
        }
        let later = remembered.chain(edits);
        own.extend(later.map(|(key, value)| (key.clone(), value.clone())));
        without_nulls(own)
    }

    /// The last answer stays while the next one is on its way, together with what was chosen since.
    pub(crate) fn shown(&self) -> Available {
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

    /// The value of a control that the daemon told, unless the user chose one or something else is
    /// asked by now.
    pub(crate) fn resolved(&self, wanted: &str) -> Option<&Value> {
        let (setup, told) = self.told.as_ref()?;
        let is_now = self.asked.as_ref() == Some(setup) && !self.edits.contains_key(wanted);
        let has_control = told.controls.iter().any(|control| key(control) == wanted);
        told.options.get(wanted).filter(|_| is_now && has_control)
    }

    /// Adds the options to the rest.
    pub(crate) fn setup(&self, rest: Setup) -> Setup {
        let own = self.own();
        Setup {
            provider_options: (!own.is_empty()).then(|| own.into_iter().collect()),
            ..rest
        }
    }

    /// `None` if the daemon was asked this already.
    pub(crate) fn question(&mut self, setup: Setup) -> Option<Setup> {
        if self.asked.as_ref() == Some(&setup) {
            return None;
        }
        self.asked = Some(setup.clone());
        Some(setup)
    }

    pub(crate) fn told(&mut self, setup: Setup, told: Available) {
        // Otherwise something else was chosen since.
        if self.asked.as_ref() == Some(&setup) {
            let keys = told.controls.iter().map(|control| key(control).to_owned());
            self.drawn_last = keys.collect();
            self.drawn.extend(self.drawn_last.iter().cloned());
            self.told = Some((setup, told));
        }
    }

    /// The daemon can't say what there is. Nothing is lost because of that.
    pub(crate) fn failed(&mut self, setup: Setup) {
        if self.asked.as_ref() == Some(&setup) {
            self.told = Some((setup, Available::default()));
        }
    }

    /// Whether the last answer is for this.
    pub(crate) fn has(&self, setup: &Setup) -> bool {
        self.told.as_ref().is_some_and(|(told, _)| told == setup)
    }

    /// The daemon can't be asked now. It has to be later, unless this is what it told last.
    pub(crate) fn wait_for(&mut self, setup: &Setup) {
        let told = self.told.as_ref().map(|(told, _)| told);
        self.asked = told.filter(|told| *told == setup).cloned();
    }

    pub(crate) fn disconnected(&mut self) {
        if self.asked.as_ref() != self.told.as_ref().map(|(setup, _)| setup) {
            self.asked = None;
        }
    }
}
