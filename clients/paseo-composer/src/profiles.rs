//! Profiles are named sets of choices for an agent: a provider, and maybe a model, a mode, a level
//! of thinking and options. The daemon keeps them for all who use it.

mod form;
pub mod roster;

use std::collections::BTreeSet;

use paseo_client::daemon_config::unchanged;
use paseo_client::directory::Choice;
use paseo_protocol::{
    AgentProfile, MutableDaemonConfig, MutableDaemonConfigPatch, ProviderSnapshotEntry,
    ProviderSnapshotEntryStatus,
};
use serde_json::Value;

use crate::controls::models::{Model, selectable, usual};
use crate::controls::{mode_label, thinking_label};
use crate::switching::{Staged, find, usual_mode};

pub use form::{Choice as FormChoice, Field, Form, Row, RowValue};

/// A profile that the user can pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub provider: String,
    /// Empty if it leaves the model alone.
    pub model: String,
    pub name: String,
    /// Such as `Claude Code · Opus 5 · Plan`.
    pub summary: String,
    pub look: Look,
}

/// How a profile looks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look {
    /// `None` stands for the icon of its provider.
    pub glyph: Option<Glyph>,
    /// `None` is as pale as other icons.
    pub hue: Option<Hue>,
}

macro_rules! keyed {
    ($(#[$about:meta])* $name:ident { $($variant:ident = $key:literal),+ $(,)? }) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            /// In the order in which the user picks from them.
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            /// How the daemon keeps it.
            pub const fn key(self) -> &'static str {
                match self {
                    $(Self::$variant => $key),+
                }
            }

            /// `None` also for those of a newer app.
            fn of(key: Option<&str>) -> Option<Self> {
                Self::ALL.iter().copied().find(|one| Some(one.key()) == key)
            }
        }
    };
}

keyed! {
    /// The icon of a profile.
    Glyph {
        Code = "code",
        Terminal = "terminal",
        Bug = "bug",
        Wrench = "wrench",
        Hammer = "hammer",
        Flask = "flask",
        TestTube = "testTube",
        Microscope = "microscope",
        Search = "search",
        Eye = "eye",
        Palette = "palette",
        Feather = "feather",
        Pencil = "pencil",
        FileText = "fileText",
        Book = "book",
        Rocket = "rocket",
        Package = "package",
        Boxes = "boxes",
        Server = "server",
        Database = "database",
        Cpu = "cpu",
        Cloud = "cloud",
        Globe = "globe",
        GitBranch = "gitBranch",
        Layers = "layers",
        Compass = "compass",
        Brain = "brain",
        Sparkles = "sparkles",
        Shield = "shield",
    }
}

keyed! {
    /// The color of a profile's icon.
    Hue {
        Violet = "violet",
        Sky = "sky",
        Emerald = "emerald",
        Orange = "orange",
        Pink = "pink",
        Indigo = "indigo",
        Teal = "teal",
        Red = "red",
        Amber = "amber",
        Blue = "blue",
    }
}

/// Text that says something. The settings can keep empty ones.
fn text(text: Option<&String>) -> Option<&str> {
    text.map(|text| text.trim()).filter(|text| !text.is_empty())
}

impl Profile {
    /// `providers` are those of the daemon, for its names of things.
    fn of(kept: &AgentProfile, providers: Option<&[ProviderSnapshotEntry]>) -> Self {
        Self {
            id: kept.id.clone(),
            provider: kept.provider.clone(),
            model: text(kept.model.as_ref()).unwrap_or_default().into(),
            name: kept.name.clone(),
            summary: Details::of(kept, providers)
                .all()
                .collect::<Vec<_>>()
                .join(" · "),
            look: Look {
                glyph: Glyph::of(kept.icon.as_deref()),
                hue: Hue::of(kept.color.as_deref()),
            },
        }
    }

    /// Those with one of the providers `works`. Settings that somebody wrote by hand can have an ID
    /// twice, and then the first one counts.
    pub fn offered(
        kept: &[AgentProfile],
        works: &[&str],
        providers: Option<&[ProviderSnapshotEntry]>,
    ) -> Vec<Self> {
        let mut seen = BTreeSet::new();
        let works = |profile: &&AgentProfile| works.contains(&&*profile.provider);
        let offered = kept.iter().filter(works);
        let offered = offered.filter(|profile| seen.insert(&profile.id));
        offered
            .map(|profile| Self::of(profile, providers))
            .collect()
    }
}

const SYSTEM_PROMPT: &str = "System prompt";

/// How many options a profile sets.
fn features(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 feature".into()),
        count => Some(format!("{count} features")),
    }
}

/// What is in a profile, for people. What is not known any more shows as its ID.
struct Details {
    provider: String,
    model: Option<String>,
    rest: Vec<String>,
}

impl Details {
    fn of(kept: &AgentProfile, providers: Option<&[ProviderSnapshotEntry]>) -> Self {
        let provider = find(providers, &kept.provider);
        let label = provider.and_then(|provider| provider.label.as_ref());
        let model = text(kept.model.as_ref()).map(|id| {
            let models = provider.and_then(|provider| provider.models.as_ref());
            let model = models.into_iter().flatten().find(|model| model.id == id);
            model.map_or(id, |model| &model.label).into()
        });
        let mode = text(kept.mode_id.as_ref()).map(|id| {
            let modes = provider.and_then(|provider| provider.modes.as_ref());
            let mode = modes.into_iter().flatten().find(|mode| mode.id == id);
            mode.map_or_else(|| id.into(), |mode| mode_label(&mode.id, Some(&mode.label)))
        });
        let thinking = text(kept.thinking_option_id.as_ref()).map(|id| thinking_label(id, None));
        let options = kept.options.as_ref().map_or(0, |options| options.len());
        let prompt = text(kept.system_prompt.as_ref()).map(|_| SYSTEM_PROMPT.into());
        let rest = [mode, thinking, features(options), prompt];
        Self {
            provider: label.unwrap_or(&kept.provider).clone(),
            model,
            rest: rest.into_iter().flatten().collect(),
        }
    }

    fn all(&self) -> impl Iterator<Item = &str> {
        let first = [Some(&self.provider), self.model.as_ref()];
        let all = first.into_iter().flatten().chain(&self.rest);
        all.map(|text| &**text)
    }

    /// All but the model.
    fn runtime(&self) -> String {
        let all = [&*self.provider].into_iter();
        let all = all.chain(self.rest.iter().map(|text| &**text));
        all.collect::<Vec<_>>().join(" · ")
    }
}

/// How much a model thinks if nobody says so.
fn usual_level(model: &Model) -> Option<&str> {
    let levels = model.thinking_options.as_deref().unwrap_or_default();
    let usual = levels.iter().find(|level| level.is_default == Some(true));
    let usual = usual.or(levels.first()).map(|level| &level.id);
    let usual = model.default_thinking_option_id.as_ref().or(usual);
    usual.map(|id| &**id)
}

fn options(kept: &AgentProfile) -> Vec<(String, Value)> {
    let options = kept.options.iter().flatten();
    options
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// What an agent of the same provider gets. `provider` is what is known of that. `None` if it is
/// not known yet which modes there are.
pub(crate) fn choices(
    kept: &AgentProfile,
    provider: Option<&ProviderSnapshotEntry>,
) -> Option<Choice> {
    let modes = modes(provider)?;
    let mode = text(kept.mode_id.as_ref()).filter(|mode| modes.contains(mode));
    let model = text(kept.model.as_ref()).map(|id| Choice::Model(id.into()));
    let mode = mode.map(|id| Choice::Mode(id.into()));
    let thinking = text(kept.thinking_option_id.as_ref()).map(|id| Choice::Thinking(id.into()));
    let options = options(kept).into_iter();
    let options = options.map(|(key, value)| Choice::Option(key, value));
    let first = [model, mode, thinking].into_iter().flatten();
    Some(Choice::Several(first.chain(options).collect()))
}

/// The IDs of the modes of a provider, once they are known.
fn modes(provider: Option<&ProviderSnapshotEntry>) -> Option<Vec<&str>> {
    let ready = provider.filter(|entry| entry.status == ProviderSnapshotEntryStatus::Ready)?;
    let modes = ready.modes.as_ref()?;
    Some(modes.iter().map(|mode| &*mode.id).collect())
}

/// What an agent goes on with if the profile has another provider.
pub(crate) fn staged(kept: &AgentProfile, provider: Option<&ProviderSnapshotEntry>) -> Staged {
    let modes = modes(provider);
    let own = text(kept.mode_id.as_ref());
    let own = own.filter(|mode| modes.as_ref().is_none_or(|modes| modes.contains(mode)));
    let id = |id: Option<&String>| Some(text(id).unwrap_or_default().to_owned());
    Staged::with(
        kept.provider.trim(),
        id(kept.model.as_ref()),
        own.or_else(|| usual_mode(provider?)).map(Into::into),
        id(kept.thinking_option_id.as_ref()),
        options(kept).into_iter().collect(),
    )
}

/// A model from which the user makes a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seed {
    pub provider: String,
    pub model: String,
    pub name: String,
}

impl Seed {
    /// A profile with what is usual for the model.
    pub fn profile(&self, id: String, providers: Option<&[ProviderSnapshotEntry]>) -> AgentProfile {
        let provider = find(providers, &self.provider);
        let models = provider.map(selectable).unwrap_or_default();
        let named = Some(self.model.trim()).filter(|model| !model.is_empty());
        let chosen = named.or(usual(&models).map(|model| &*model.id));
        let model = models.iter().find(|model| Some(&*model.id) == chosen);
        let level = model.and_then(|model| usual_level(model));
        let label = model.map(|model| &*model.label);
        let provider_label = provider.and_then(|provider| provider.label.as_deref());
        let names = [Some(self.name.trim()), label, chosen, provider_label];
        let name = names.into_iter().flatten().find(|name| !name.is_empty());
        AgentProfile {
            id,
            name: name.unwrap_or(&self.provider).into(),
            icon: None,
            color: None,
            provider: self.provider.clone(),
            model: chosen.map(Into::into),
            mode_id: provider.and_then(usual_mode).map(Into::into),
            thinking_option_id: level.map(Into::into),
            feature_values: None,
            options: Some(Default::default()),
            system_prompt: None,
            notes: None,
            extra: Default::default(),
        }
    }
}

/// What to write so that the daemon has one more profile.
pub fn add(profile: AgentProfile, config: &MutableDaemonConfig) -> MutableDaemonConfigPatch {
    let mut all = config.agent_profiles.clone().unwrap_or_default();
    all.push(profile);
    patch(all)
}

/// What to write so that the daemon has a profile no more. `None` if it has none with that ID.
pub fn remove(id: &str, config: &MutableDaemonConfig) -> Option<MutableDaemonConfigPatch> {
    let all = config.agent_profiles.as_deref()?;
    let rest = all.iter().filter(|profile| profile.id != id);
    let rest: Vec<_> = rest.cloned().collect();
    (rest.len() < all.len()).then(|| patch(rest))
}

fn patch(all: Vec<AgentProfile>) -> MutableDaemonConfigPatch {
    MutableDaemonConfigPatch {
        agent_profiles: Some(all),
        ..unchanged()
    }
}

/// These are Paseo's own cases, but for the last two.
#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn kept(more: Value) -> AgentProfile {
        let mut kept = json!({ "id": "one", "name": "UI work", "provider": "claude" });
        let more = more.as_object().unwrap().clone();
        kept.as_object_mut().unwrap().extend(more);
        serde_json::from_value(kept).unwrap()
    }

    fn providers() -> Vec<ProviderSnapshotEntry> {
        let levels = json!([
            { "id": "think", "label": "Think" }, { "id": "think-hard", "label": "Think hard" },
        ]);
        let entries = json!([
            {
                "provider": "claude", "status": "ready", "label": "Claude Code",
                "defaultModeId": "plan",
                "modes": [
                    { "id": "plan", "label": "Plan" },
                    { "id": "accept-edits", "label": "Accept edits" },
                ],
                "models": [
                    { "provider": "claude", "id": "haiku", "label": "Haiku 4.5" },
                    {
                        "provider": "claude", "id": "opus", "label": "Opus 5", "isDefault": true,
                        "thinkingOptions": levels,
                    },
                ],
            },
            {
                "provider": "opencode", "status": "ready", "label": "OpenCode",
                "modes": [{ "id": "build", "label": "Build" }],
                "models": [{
                    "provider": "opencode", "id": "openrouter/kimi", "label": "openrouter/kimi",
                }],
            },
        ]);
        serde_json::from_value(entries).unwrap()
    }

    fn several(more: Value) -> Vec<Choice> {
        match choices(&kept(more), Some(&providers()[0])) {
            Some(Choice::Several(all)) => all,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn only_profiles_of_providers_that_work_are_offered() {
        let all = [
            kept(json!({ "id": "a", "name": "First" })),
            kept(json!({ "id": "b", "provider": "codex" })),
            kept(json!({ "id": "a", "name": "Second" })),
        ];
        let offered = Profile::offered(&all, &["claude"], None);
        let names: Vec<_> = offered.iter().map(|profile| &*profile.name).collect();
        assert_eq!(names, ["First"]);
        assert_eq!(offered[0].look, Look::default());
    }

    #[test]
    fn the_summary_names_what_it_has() {
        let known = providers();
        let shown = |kept: AgentProfile, providers| Profile::of(&kept, providers).summary;
        let full = json!({
            "provider": "opencode", "model": " openrouter/kimi ", "modeId": "build",
            "thinkingOptionId": "high", "options": { "fast_mode": true }, "systemPrompt": "Be good",
        });
        let full = shown(kept(full), Some(&known));
        let expected = "OpenCode · openrouter/kimi · Build · High · 1 feature · System prompt";
        assert_eq!(full, expected);
        let blank = json!({ "provider": "own", "model": " ", "systemPrompt": " ", "options": {} });
        assert_eq!(shown(kept(blank), Some(&known)), "own");
        let gone = json!({ "model": "old", "modeId": "acceptAll", "options": { "a": 1, "b": 2 } });
        assert_eq!(
            shown(kept(gone), None),
            "claude · old · acceptAll · 2 features"
        );
    }

    #[test]
    fn an_agent_gets_what_the_profile_names_and_nothing_else() {
        let all = several(json!({
            "model": " opus ", "modeId": "plan", "thinkingOptionId": "think-hard",
            "options": { "web_search": true }, "systemPrompt": "Focus on UI tokens.",
        }));
        let expected = [
            Choice::Model("opus".into()),
            Choice::Mode("plan".into()),
            Choice::Thinking("think-hard".into()),
            Choice::Option("web_search".into(), true.into()),
        ];
        assert_eq!(all, expected);
        let blank = json!({ "model": "  ", "modeId": "", "options": {} });
        assert_eq!(several(blank), []);
    }

    #[test]
    fn a_mode_has_to_be_there() {
        assert_eq!(several(json!({ "modeId": "removed" })), []);
        let plan = kept(json!({ "modeId": "plan" }));
        assert_eq!(choices(&plan, None), None);
        let mut loading = providers().remove(0);
        loading.status = ProviderSnapshotEntryStatus::Loading;
        assert_eq!(choices(&plan, Some(&loading)), None);
    }

    #[test]
    fn a_model_makes_a_profile_with_what_is_usual() {
        let seed = |model: &str, name: &str| Seed {
            provider: "claude".into(),
            model: model.into(),
            name: name.into(),
        };
        let made = seed("opus", "Mine").profile("new".into(), Some(&providers()));
        let expected = json!({
            "id": "new", "name": "Mine", "provider": "claude", "model": "opus", "modeId": "plan",
            "thinkingOptionId": "think", "options": {},
        });
        assert_eq!(json!(made), expected);
        let made = seed("haiku", " ").profile("new".into(), Some(&providers()));
        assert_eq!((&*made.name, made.thinking_option_id), ("Haiku 4.5", None));
        let made = seed("", "").profile("new".into(), Some(&providers()));
        assert_eq!(made.model.as_deref(), Some("opus"));
        let made = seed("x", "").profile("new".into(), None);
        assert_eq!((&*made.name, made.mode_id), ("x", None));
    }

    #[test]
    fn a_look_is_known_by_its_key() {
        let look = |icon: &str, color: &str| {
            Profile::of(&kept(json!({ "icon": icon, "color": color })), None).look
        };
        let known = look("testTube", "sky");
        assert_eq!(
            (known.glyph, known.hue),
            (Some(Glyph::TestTube), Some(Hue::Sky))
        );
        assert_eq!(look("from-tomorrow", "none"), Look::default());
        assert_eq!((Glyph::ALL.len(), Hue::ALL.len()), (29, 10));
    }

    #[test]
    fn a_change_keeps_all_other_profiles() {
        let config =
            json!({ "mcp": { "injectIntoAgents": false }, "agentProfiles": [kept(json!({}))] });
        let config: MutableDaemonConfig = serde_json::from_value(config).unwrap();
        let ids = |patch: MutableDaemonConfigPatch| {
            let patch = json!(patch);
            assert_eq!(
                patch.as_object().unwrap().len(),
                1,
                "it writes nothing else"
            );
            let all = patch["agentProfiles"].as_array().unwrap().clone();
            all.iter()
                .map(|one| one["id"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(add(kept(json!({ "id": "two" })), &config)),
            ["one", "two"]
        );
        assert_eq!(ids(remove("one", &config).unwrap()), [""; 0]);
        assert_eq!(remove("two", &config), None);
    }
}
