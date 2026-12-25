//! All profiles of a daemon, as the settings list them, and how the user changes the list.

use paseo_protocol::ProviderSnapshotEntry;
use paseo_protocol::{AgentProfile, MutableDaemonConfig, MutableDaemonConfigPatch};

use super::{Details, Look, Profile, patch};

/// A profile in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub look: Look,
    /// The short name of its model, or else its provider.
    pub model: String,
    /// All but the model.
    pub runtime: String,
    pub summary: String,
    pub notes: Option<String>,
}

/// The profiles that have `query` in them. All of them if it is blank.
pub fn listed(
    kept: &[AgentProfile],
    query: &str,
    providers: Option<&[ProviderSnapshotEntry]>,
) -> Vec<Entry> {
    let query = query.trim().to_lowercase();
    let all = kept.iter().filter_map(|kept| {
        let details = Details::of(kept, providers);
        (query.is_empty() || has(kept, &details, &query)).then(|| entry(kept, details, providers))
    });
    all.collect()
}

fn has(kept: &AgentProfile, details: &Details, query: &str) -> bool {
    let own = [Some(&kept.name), Some(&kept.provider)];
    let more = [&kept.system_prompt, &kept.notes, &kept.model];
    let own = own.into_iter().chain(more.map(Option::as_ref)).flatten();
    let shown = details.all();
    let mut all = own.map(|text| &**text).chain(shown);
    all.any(|text| text.to_lowercase().contains(query))
}

fn entry(
    kept: &AgentProfile,
    details: Details,
    providers: Option<&[ProviderSnapshotEntry]>,
) -> Entry {
    let profile = Profile::of(kept, providers);
    let model = details.model.as_deref().map(short);
    Entry {
        id: profile.id,
        name: profile.name,
        provider: profile.provider,
        look: profile.look,
        model: model.unwrap_or(&details.provider).into(),
        runtime: details.runtime(),
        summary: profile.summary,
        notes: kept.notes.clone().filter(|notes| !notes.is_empty()),
    }
}

/// What comes after the last slash, as in `openrouter/moonshotai/kimi-k3.1-pro`.
fn short(model: &str) -> &str {
    let model = model.trim();
    match model.rsplit_once('/') {
        Some((from, name)) if !from.is_empty() && !name.is_empty() => name,
        _ => model,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    ToTop,
}

fn all(config: &MutableDaemonConfig) -> Vec<AgentProfile> {
    config.agent_profiles.clone().unwrap_or_default()
}

fn place(all: &[AgentProfile], id: &str) -> Option<usize> {
    all.iter().position(|profile| profile.id == id)
}

/// Puts a profile in the place of the one with the same ID. It does nothing if that is gone.
pub fn replace(profile: AgentProfile, config: &MutableDaemonConfig) -> MutableDaemonConfigPatch {
    let mut all = all(config);
    for kept in all.iter_mut().filter(|kept| kept.id == profile.id) {
        *kept = profile.clone();
    }
    patch(all)
}

/// Puts a copy with the ID `copy` below a profile. `None` if that is gone.
pub fn duplicate(
    id: &str,
    copy: String,
    config: &MutableDaemonConfig,
) -> Option<MutableDaemonConfigPatch> {
    let mut all = all(config);
    let at = place(&all, id)?;
    let own = &all[at];
    let twin = AgentProfile {
        id: copy,
        name: format!("{} (copy)", own.name),
        ..own.clone()
    };
    all.insert(at + 1, twin);
    Some(patch(all))
}

/// `None` if the profile is gone or can't go there.
pub fn shift(id: &str, to: Move, config: &MutableDaemonConfig) -> Option<MutableDaemonConfigPatch> {
    let mut all = all(config);
    let at = place(&all, id)?;
    let to = match to {
        Move::Up => at.checked_sub(1)?,
        Move::Down => at + 1,
        Move::ToTop => 0,
    };
    if to == at || to >= all.len() {
        return None;
    }
    let profile = all.remove(at);
    all.insert(to, profile);
    Some(patch(all))
}

/// Brings the profiles in the order of `ids`. Others that came since are at the end.
pub fn arrange(ids: &[String], config: &MutableDaemonConfig) -> MutableDaemonConfigPatch {
    let mut rest = all(config);
    let mut sorted = Vec::with_capacity(rest.len());
    for id in ids {
        if let Some(at) = place(&rest, id) {
            sorted.push(rest.remove(at));
        }
    }
    sorted.append(&mut rest);
    patch(sorted)
}

/// What the user can do with the list.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// At the end.
    Add(AgentProfile),
    /// In the place of the one with the same ID.
    Replace(AgentProfile),
    /// Below the profile `id`, with the ID `copy`.
    Duplicate {
        id: String,
        copy: String,
    },
    Shift(String, Move),
    /// All IDs in their new order.
    Arrange(Vec<String>),
    Remove(String),
}

impl Change {
    /// What to write. `None` if there is nothing to change, such as when the profile is gone.
    pub fn patch(self, config: &MutableDaemonConfig) -> Option<MutableDaemonConfigPatch> {
        match self {
            Self::Add(profile) => Some(super::add(profile, config)),
            Self::Replace(profile) => Some(replace(profile, config)),
            Self::Duplicate { id, copy } => duplicate(&id, copy, config),
            Self::Shift(id, to) => shift(&id, to, config),
            Self::Arrange(ids) => Some(arrange(&ids, config)),
            Self::Remove(id) => super::remove(&id, config),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn all(all: Value) -> Vec<AgentProfile> {
        serde_json::from_value(all).unwrap()
    }

    fn config() -> MutableDaemonConfig {
        let profile = |id: &str| json!({ "id": id, "name": id, "provider": "mock" });
        let config = json!({
            "mcp": { "injectIntoAgents": false },
            "agentProfiles": [profile("a"), profile("b"), profile("c")],
        });
        serde_json::from_value(config).unwrap()
    }

    fn names(patch: MutableDaemonConfigPatch) -> Vec<String> {
        let all = patch.agent_profiles.unwrap();
        all.into_iter().map(|profile| profile.name).collect()
    }

    #[test]
    fn a_profile_shows_its_short_model_and_the_rest() {
        let kept = all(json!([
            {
                "id": "a", "name": "A", "provider": "claude", "model": "openrouter/moonshot/kimi",
                "modeId": "plan", "notes": "Use for UI",
            },
            { "id": "b", "name": "B", "provider": "claude", "notes": "" },
        ]));
        let listed = listed(&kept, " ", None);
        assert_eq!(listed[0].model, "kimi");
        assert_eq!(listed[0].runtime, "claude · plan");
        let summary = "claude · openrouter/moonshot/kimi · plan";
        assert_eq!(listed[0].summary, summary);
        assert_eq!(listed[0].notes.as_deref(), Some("Use for UI"));
        assert_eq!((&*listed[1].model, &listed[1].notes), ("claude", &None));
        assert_eq!((short("a/"), short("/a")), ("a/", "/a"));
    }

    #[test]
    fn a_search_looks_at_all_texts() {
        let kept = all(json!([
            {
                "id": "a", "name": "Painter", "provider": "claude", "model": "opus",
                "systemPrompt": "Be bold", "notes": "Use for UI", "options": { "fast": true },
            },
            { "id": "b", "name": "Other", "provider": "codex" },
        ]));
        let providers = json!([{ "provider": "claude", "status": "ready", "label": "The Maker" }]);
        let providers: Vec<ProviderSnapshotEntry> = serde_json::from_value(providers).unwrap();
        for query in [
            "PAINT",
            "bold",
            "for ui",
            " opus ",
            "claude",
            "maker",
            "1 feature",
            "system p",
        ] {
            let found = listed(&kept, query, Some(&providers));
            let ids: Vec<_> = found.iter().map(|one| &*one.id).collect();
            assert_eq!(ids, ["a"], "{query}");
        }
        assert!(listed(&kept, "nothing", None).is_empty());
    }

    #[test]
    fn a_profile_moves_within_the_list() {
        let moved = |id: &str, to| shift(id, to, &config()).map(names);
        assert_eq!(moved("b", Move::Up).unwrap(), ["b", "a", "c"]);
        assert_eq!(moved("b", Move::Down).unwrap(), ["a", "c", "b"]);
        assert_eq!(moved("c", Move::ToTop).unwrap(), ["c", "a", "b"]);
        assert_eq!(moved("a", Move::Up), None);
        assert_eq!(moved("a", Move::ToTop), None);
        assert_eq!(moved("c", Move::Down), None);
        assert_eq!(moved("x", Move::Up), None);
    }

    #[test]
    fn a_new_order_keeps_profiles_that_came_since() {
        let ids = ["c", "gone", "a"].map(ToOwned::to_owned);
        assert_eq!(names(arrange(&ids, &config())), ["c", "a", "b"]);
    }

    #[test]
    fn a_copy_comes_below_and_a_changed_one_in_the_same_place() {
        let copied = duplicate("a", "new".into(), &config()).unwrap();
        assert_eq!(copied.agent_profiles.as_ref().unwrap()[1].id, "new");
        assert_eq!(names(copied), ["a", "a (copy)", "b", "c"]);
        assert_eq!(duplicate("x", "new".into(), &config()), None);
        let changed = AgentProfile {
            name: "B".into(),
            ..config().agent_profiles.unwrap()[1].clone()
        };
        assert_eq!(names(replace(changed, &config())), ["a", "B", "c"]);
    }
}
