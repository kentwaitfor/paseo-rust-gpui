//! What a provider offers.

use std::collections::BTreeMap;

use paseo_protocol::{AgentProfile, ProviderSnapshotEntry, ProviderSnapshotEntryStatus};

use crate::controls::models::selectable;
use crate::profiles::Profile;

/// A model in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub provider: String,
    /// The provider's name.
    pub provider_label: String,
    /// Empty stands for whatever the provider takes by itself.
    pub model: String,
    pub label: String,
    pub description: Option<String>,
    /// A newer one took its place.
    pub is_older: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Models {
    Ready(Vec<Row>),
    Loading,
    /// With why.
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub id: String,
    pub label: String,
    pub models: Models,
    /// The models that the user picked to be seen first, in their order.
    pub picked: Vec<String>,
}

/// Why models are behind a fold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    /// The user picked others.
    All,
    Older,
}

/// The models of a provider in two parts. The first is never empty if there are any.
#[derive(Debug, Default)]
pub(super) struct Parts<'a> {
    pub(super) first: Vec<&'a Row>,
    /// Never without a model.
    pub(super) folded: Option<(Fold, Vec<&'a Row>)>,
}

/// What there is to choose from, and what is chosen now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    pub providers: Vec<Provider>,
    /// Whether it may be a model of another provider.
    pub can_switch: bool,
    pub provider: String,
    pub model: String,
    /// `None` if the daemon keeps none for this, or if its settings are not known yet.
    pub profiles: Option<Vec<Profile>>,
    /// Whether the app has a place to edit them. Without it, nothing leads there.
    pub can_edit_profiles: bool,
}

impl Provider {
    fn of(entry: &ProviderSnapshotEntry) -> Self {
        let label = entry.label.as_ref().unwrap_or(&entry.provider);
        Self {
            id: entry.provider.clone(),
            label: label.clone(),
            models: Models::of(entry, label),
            picked: entry.shown_models.clone().unwrap_or_default(),
        }
    }

    pub(super) fn rows(&self) -> &[Row] {
        match &self.models {
            Models::Ready(rows) => rows,
            Models::Loading | Models::Failed(_) => &[],
        }
    }

    pub(super) fn parts(&self) -> Parts<'_> {
        let rows = self.rows();
        let by_id: BTreeMap<_, _> = rows.iter().map(|row| (&row.model, row)).collect();
        let picked: Vec<_> = self
            .picked
            .iter()
            .filter_map(|id| by_id.get(id).copied())
            .collect();
        let (first, folded, why): (Vec<_>, Vec<_>, _) = if picked.is_empty() {
            let (older, newer): (Vec<_>, Vec<_>) = rows.iter().partition(|row| row.is_older);
            if newer.is_empty() {
                (older, newer, Fold::Older)
            } else {
                (newer, older, Fold::Older)
            }
        } else {
            let rest = rows.iter().filter(|row| !self.picked.contains(&row.model));
            (picked, rest.collect(), Fold::All)
        };
        let folded = (!folded.is_empty()).then_some((why, folded));
        Parts { first, folded }
    }
}

impl Models {
    fn of(entry: &ProviderSnapshotEntry, label: &str) -> Self {
        if entry.models.as_ref().is_none_or(Vec::is_empty) {
            let usual = match entry.status {
                ProviderSnapshotEntryStatus::Ready if entry.models.is_some() => None,
                ProviderSnapshotEntryStatus::Ready | ProviderSnapshotEntryStatus::Loading => {
                    return Self::Loading;
                }
                ProviderSnapshotEntryStatus::Unavailable => Some("Unavailable"),
                ProviderSnapshotEntryStatus::Error => Some("Unknown error"),
            };
            if let Some(usual) = usual {
                let why = entry.error.as_deref().unwrap_or(usual);
                return Self::Failed(why.into());
            }
        }
        let row = |model: &str, name: &str| Row {
            provider: entry.provider.clone(),
            provider_label: label.into(),
            model: model.into(),
            label: name.into(),
            description: None,
            is_older: false,
        };
        let mut rows: Vec<_> = selectable(entry)
            .into_iter()
            .map(|model| Row {
                description: Some(model.description.as_ref().unwrap_or(&model.id).clone()),
                is_older: model.legacy == Some(true),
                ..row(&model.id, &model.label)
            })
            .collect();
        if rows.is_empty() {
            rows.push(row("", "Default"));
        }
        Self::Ready(rows)
    }
}

impl Offer {
    /// The models of all providers that work, and of `provider` in any case. `providers` are `None`
    /// until they came.
    pub fn all(
        providers: Option<&[ProviderSnapshotEntry]>,
        provider: &str,
        model: Option<&str>,
    ) -> Self {
        let works = |entry: &&ProviderSnapshotEntry| {
            let is_on = entry.enabled != Some(false);
            entry.provider == provider
                || is_on && entry.status != ProviderSnapshotEntryStatus::Unavailable
        };
        let all = providers.into_iter().flatten().filter(works);
        let all: Vec<_> = all.map(Provider::of).collect();
        if all.is_empty() {
            return Self {
                can_switch: true,
                ..Self::own(providers, provider, model)
            };
        }
        Self {
            providers: all,
            can_switch: true,
            provider: provider.into(),
            model: model.unwrap_or_default().into(),
            profiles: None,
            can_edit_profiles: false,
        }
    }

    /// The same with those of the profiles `kept` that an agent can have here. `providers` are those
    /// of the daemon, for its names of things.
    pub fn show_profiles(
        &mut self,
        kept: Option<&[AgentProfile]>,
        providers: Option<&[ProviderSnapshotEntry]>,
    ) {
        let works: Vec<_> = self.providers.iter().map(|one| &*one.id).collect();
        self.profiles = kept.map(|kept| Profile::offered(kept, &works, providers));
    }

    /// The profiles with the model. The last one stands for them all.
    pub fn profiles_of(&self, row: &Row) -> Vec<&Profile> {
        let profiles = self.profiles.iter().flatten();
        let has = |profile: &&Profile| {
            !row.model.is_empty() && profile.provider == row.provider && profile.model == row.model
        };
        profiles.filter(has).collect()
    }

    /// The models of the agent's own provider. `providers` are `None` until they came.
    pub fn own(
        providers: Option<&[ProviderSnapshotEntry]>,
        provider: &str,
        model: Option<&str>,
    ) -> Self {
        let mut entries = providers.into_iter().flatten();
        let own = entries
            .find(|entry| entry.provider == provider)
            .map(Provider::of);
        let own = own.unwrap_or_else(|| Provider {
            id: provider.into(),
            label: provider.into(),
            models: Models::Loading,
            picked: Vec::new(),
        });
        Self {
            providers: vec![own],
            can_switch: false,
            provider: provider.into(),
            model: model.unwrap_or_default().into(),
            profiles: None,
            can_edit_profiles: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn models(entry: &Value) -> Models {
        let entry: ProviderSnapshotEntry = serde_json::from_value(entry.clone()).unwrap();
        let mut offer = Offer::own(Some(&[entry]), "own", None);
        offer.providers.remove(0).models
    }

    fn failed(why: &str) -> Models {
        Models::Failed(why.into())
    }

    #[test]
    fn a_provider_without_models_says_why() {
        let entry = |status: &str| json!({ "provider": "own", "status": status });
        assert_eq!(models(&entry("loading")), Models::Loading);
        assert_eq!(models(&entry("ready")), Models::Loading);
        assert_eq!(models(&entry("unavailable")), failed("Unavailable"));
        assert_eq!(models(&entry("error")), failed("Unknown error"));
        let mut signed_out = entry("error");
        signed_out["error"] = "Not signed in".into();
        assert_eq!(models(&signed_out), failed("Not signed in"));
        assert_eq!(
            Offer::own(None, "own", None).providers[0].models,
            Models::Loading
        );
    }

    #[test]
    fn models_have_their_id_as_the_description_if_they_have_none() {
        let entry = json!({
            "provider": "own", "status": "ready", "label": "Own", "models": [
                { "provider": "own", "id": "a", "label": "A", "legacy": true },
                { "provider": "own", "id": "b", "label": "B", "description": "Best" },
                { "provider": "own", "id": "c", "label": "C", "isSelectable": false },
            ],
        });
        let Models::Ready(rows) = models(&entry) else {
            panic!("they are there");
        };
        let shown: Vec<_> = rows
            .iter()
            .map(|row| (&*row.model, row.description.as_deref(), row.is_older))
            .collect();
        assert_eq!(shown, [("a", Some("a"), true), ("b", Some("Best"), false)]);
        assert_eq!(rows[0].provider_label, "Own");
    }

    #[test]
    fn a_provider_can_choose_the_model_itself() {
        let entry = json!({ "provider": "own", "status": "ready", "models": [] });
        let Models::Ready(rows) = models(&entry) else {
            panic!("there is one");
        };
        assert_eq!(
            (&*rows[0].model, &*rows[0].label, rows.len()),
            ("", "Default", 1)
        );
    }
}
