//! The AI providers of a daemon, with their models and modes.
//!
//! They can differ by the folder that an agent works in, and are often the same for all. They are
//! large, so the daemon names each such catalog by its content, and leaves it out if the client has
//! one of that name.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use paseo_protocol::{
    CompactProviderSnapshot, CompactProviderSnapshotEntry, CompactProviderSnapshotModel,
    GetProvidersSnapshotRequestMessage, GetProvidersSnapshotResponseMessagePayload,
    ProviderSnapshotEntry, ProviderSnapshotEntryModelsItem, ProviderSnapshotThinkingSet,
    ProvidersSnapshotUpdateMessagePayload,
};

use crate::questions::{Ask, Failure};

/// What the daemon says of all its providers. Copies cost little.
pub type Catalog = Arc<[ProviderSnapshotEntry]>;

/// So many are held, and named to the daemon.
const MOST: usize = 16;

/// The catalogs that came so far, with the one that was named last in front.
#[derive(Debug, Default)]
pub struct Catalogs(VecDeque<(String, Catalog)>);

/// A catalog from the daemon, or only its name.
#[derive(Debug, Clone)]
pub struct Told {
    entries: Vec<ProviderSnapshotEntry>,
    compact: Option<CompactProviderSnapshot>,
    name: Option<String>,
}

impl From<GetProvidersSnapshotResponseMessagePayload> for Told {
    fn from(said: GetProvidersSnapshotResponseMessagePayload) -> Self {
        Self {
            entries: said.entries,
            compact: said.compact_snapshot,
            name: said.snapshot_hash,
        }
    }
}

impl From<ProvidersSnapshotUpdateMessagePayload> for Told {
    fn from(said: ProvidersSnapshotUpdateMessagePayload) -> Self {
        Self {
            entries: said.entries,
            compact: said.compact_snapshot,
            name: said.snapshot_hash,
        }
    }
}

impl Catalogs {
    /// Asks for the providers of agents in a folder.
    pub fn question(&self, folder: Option<&str>) -> GetProvidersSnapshotRequestMessage {
        let names: Vec<_> = self.0.iter().map(|(name, _)| name.clone()).collect();
        GetProvidersSnapshotRequestMessage {
            r#type: Default::default(),
            cwd: folder.map(Into::into),
            // Daemons before 0.21.3 only look at this one.
            if_none_match: names.first().cloned(),
            known_hashes: (!names.is_empty()).then_some(names),
            request_id: String::new(),
        }
    }

    /// `None` if the daemon only named a catalog that is not here. [`Self::question`] brings it.
    pub fn take(&mut self, told: Told) -> Result<Option<Catalog>, Failure> {
        let Some(name) = told.name else {
            let entries = match told.compact {
                Some(compact) => expand(compact)?,
                None => told.entries,
            };
            return Ok(Some(entries.into_iter().map(without_doubles).collect()));
        };
        let held = self.0.iter().position(|(held, _)| *held == name);
        let held = held.and_then(|at| self.0.remove(at));
        let catalog = match (held, told.compact) {
            (Some((_, held)), _) => held,
            (None, Some(compact)) => {
                let entries = expand(compact)?;
                entries.into_iter().map(without_doubles).collect()
            }
            (None, None) if told.entries.is_empty() => return Ok(None),
            (None, None) => told.entries.into_iter().map(without_doubles).collect(),
        };
        self.0.push_front((name, catalog.clone()));
        self.0.truncate(MOST);
        Ok(Some(catalog))
    }
}

/// Models that think alike share their levels on the way here.
fn expand(compact: CompactProviderSnapshot) -> Result<Vec<ProviderSnapshotEntry>, Failure> {
    let sets = compact.thinking_sets;
    let entries = compact.entries.into_iter();
    entries.map(|entry| expand_entry(entry, &sets)).collect()
}

fn expand_entry(
    entry: CompactProviderSnapshotEntry,
    sets: &[ProviderSnapshotThinkingSet],
) -> Result<ProviderSnapshotEntry, Failure> {
    let provider = &entry.provider;
    let models = entry.models.map(|models| {
        let models = models.into_iter();
        models
            .map(|model| expand_model(provider, model, sets))
            .collect()
    });
    Ok(ProviderSnapshotEntry {
        models: models.transpose()?,
        provider: entry.provider,
        status: entry.status,
        enabled: entry.enabled,
        source: entry.source,
        error: entry.error,
        modes: entry.modes,
        fetched_at: entry.fetched_at,
        label: entry.label,
        description: entry.description,
        icon_svg: entry.icon_svg,
        docs_url: entry.docs_url,
        default_mode_id: entry.default_mode_id,
        launch_wrap: entry.launch_wrap,
        shown_models: entry.shown_models,
    })
}

fn expand_model(
    provider: &str,
    model: CompactProviderSnapshotModel,
    sets: &[ProviderSnapshotThinkingSet],
) -> Result<ProviderSnapshotEntryModelsItem, Failure> {
    let set = match model.thinking_set {
        Some(at) => {
            let set = usize::try_from(at).ok().and_then(|at| sets.get(at));
            let broken = || Failure::Broken(GetProvidersSnapshotRequestMessage::ANSWER.into());
            Some(set.ok_or_else(broken)?)
        }
        None => None,
    };
    let usual = set.and_then(|set| set.default_option_id.clone());
    Ok(ProviderSnapshotEntryModelsItem {
        provider: provider.into(),
        id: model.id,
        aliases: model.aliases,
        is_selectable: model.is_selectable,
        label: model.label,
        description: model.description,
        is_default: model.is_default,
        metadata: model.metadata,
        context_window_max_tokens: model.context_window_max_tokens,
        thinking_options: set.map(|set| set.options.clone()),
        default_thinking_option_id: usual.or(model.default_thinking_option_id),
        legacy: model.legacy,
    })
}

/// The first of several models with the same ID counts.
fn without_doubles(mut entry: ProviderSnapshotEntry) -> ProviderSnapshotEntry {
    let mut known = HashSet::new();
    if let Some(models) = &mut entry.models {
        models.retain(|model| known.insert(model.id.clone()));
    }
    entry
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn told(name: Option<&str>, compact: Option<Value>) -> Told {
        let said = json!({
            "entries": [], "compactSnapshot": compact, "snapshotHash": name,
            "generatedAt": "2026-01-01T00:00:00.000Z", "requestId": "r",
        });
        let mut said = said;
        said.as_object_mut()
            .unwrap()
            .retain(|_, value| !value.is_null());
        let said: GetProvidersSnapshotResponseMessagePayload =
            serde_json::from_value(said).unwrap();
        said.into()
    }

    fn compact(model: &str) -> Value {
        json!({
            "entries": [{
                "provider": "pi", "status": "ready", "modes": [{ "id": "build", "label": "Build" }],
                "models": [
                    { "id": model, "label": "A", "thinkingSet": 0 },
                    { "id": "b", "label": "B", "thinkingSet": 0 },
                    { "id": "b", "label": "Again" },
                    { "id": "c", "label": "C", "defaultThinkingOptionId": "low" },
                ],
            }],
            "thinkingSets": [{
                "options": [{ "id": "high", "label": "High" }], "defaultOptionId": "high",
            }],
        })
    }

    #[test]
    fn models_share_their_levels() {
        let catalog = Catalogs::default().take(told(None, Some(compact("a"))));
        let catalog = catalog.unwrap().unwrap();
        let models = catalog[0].models.as_ref().unwrap();
        let shown = models.iter().map(|model| {
            let levels = model.thinking_options.as_ref().map(Vec::len);
            let usual = model.default_thinking_option_id.as_deref();
            (&*model.provider, &*model.label, levels, usual)
        });
        let expected = [
            ("pi", "A", Some(1), Some("high")),
            ("pi", "B", Some(1), Some("high")),
            ("pi", "C", None, Some("low")),
        ];
        assert!(shown.eq(expected));
        assert_eq!(catalog[0].modes.as_ref().map(Vec::len), Some(1));
    }

    #[test]
    fn levels_that_did_not_come_are_a_fault() {
        let mut broken = compact("a");
        broken["thinkingSets"] = json!([]);
        let taken = Catalogs::default().take(told(None, Some(broken)));
        assert!(matches!(taken, Err(Failure::Broken(_))));
    }

    #[test]
    fn a_catalog_that_is_here_does_not_come_again() {
        let mut all = Catalogs::default();
        assert_eq!(all.question(Some("/a")).known_hashes, None);
        assert_eq!(all.take(told(Some("one"), None)), Ok(None));
        let one = all.take(told(Some("one"), Some(compact("a")))).unwrap();
        all.take(told(Some("two"), Some(compact("z")))).unwrap();
        let question = all.question(Some("/b"));
        assert_eq!(question.if_none_match.as_deref(), Some("two"));
        assert_eq!(question.known_hashes.unwrap(), ["two", "one"]);
        let again = all.take(told(Some("one"), None)).unwrap();
        assert!(Arc::ptr_eq(&again.unwrap(), &one.unwrap()));
        assert_eq!(all.question(None).known_hashes.unwrap(), ["one", "two"]);
    }

    #[test]
    fn only_the_latest_are_held() {
        let mut all = Catalogs::default();
        for number in 0..20 {
            let name = number.to_string();
            all.take(told(Some(&name), Some(compact("a")))).unwrap();
        }
        let names = all.question(None).known_hashes.unwrap();
        assert_eq!((names.len(), &*names[0]), (MOST, "19"));
    }
}
