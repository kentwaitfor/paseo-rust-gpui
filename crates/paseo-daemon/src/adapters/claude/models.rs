//! Claude's models. Claude Code does not describe them, so they are listed here, as in Paseo.

use std::path::Path;

use paseo_core::agents::{Model, Thinking};
use serde_json::{Map, Value, json};

use super::setup::Version;
use crate::providers::Levels;

const MILLION: u64 = 1_000_000;
const SMALL: u64 = 200_000;
/// Without the extra high level.
const STANDARD: &[&str] = &["low", "medium", "high", "max"];
const EXTRA_HIGH: &[&str] = &["low", "medium", "high", "xhigh", "max"];
const USUAL_LEVEL: &str = "high";
/// The choice not to think at all.
pub const NO_THINKING: &str = "off";
/// Older versions of Claude Code offer it as a thinking level, and newer ones as a setting.
pub const ULTRACODE: &str = "ultracode";
/// The first version with ultracode as a setting.
const SEPARATE_ULTRACODE_SINCE: Version = Version(2, 1, 284);

struct Known {
    id: &'static str,
    label: &'static str,
    /// What the list says after the name.
    description: &'static str,
    /// The first version of Claude Code that can use it.
    since: Option<Version>,
    context: u64,
    levels: &'static [&'static str],
    usual_level: &'static str,
    can_skip_thinking: bool,
    fast: bool,
    older: bool,
    /// The available model with the highest number is the default.
    priority: u8,
}

const NEW: Known = Known {
    id: "",
    label: "",
    description: "",
    since: None,
    context: MILLION,
    levels: EXTRA_HIGH,
    usual_level: USUAL_LEVEL,
    can_skip_thinking: false,
    fast: false,
    older: false,
    priority: 0,
};
const OLD: Known = Known { older: true, ..NEW };

/// The models for people with verified access are not listed, because only Claude Code can say who
/// has it. An agent that has one of them still works.
const KNOWN: &[Known] = &[
    Known {
        id: "claude-opus-5-6",
        label: "Opus 5.6",
        description: "Opus 5.6 · Latest release",
        since: Some(Version(2, 1, 354)),
        usual_level: "medium",
        fast: true,
        priority: 4,
        ..NEW
    },
    Known {
        id: "claude-opus-5-5",
        label: "Opus 5.5",
        description: "Opus 5.5 · Previous release",
        since: Some(Version(2, 1, 280)),
        usual_level: "medium",
        fast: true,
        priority: 3,
        ..OLD
    },
    Known {
        id: "claude-opus-5",
        label: "Opus 5",
        description: "Opus 5 · Previous release",
        since: Some(Version(2, 1, 219)),
        can_skip_thinking: true,
        fast: true,
        priority: 2,
        ..OLD
    },
    Known {
        id: "claude-fable-5-2",
        label: "Fable 5.2",
        description: "Fable 5.2 · Most powerful model",
        since: Some(Version(2, 1, 321)),
        usual_level: "medium",
        fast: true,
        ..NEW
    },
    Known {
        id: "claude-fable-5-1",
        label: "Fable 5.1",
        description: "Fable 5.1 · Previous release",
        ..OLD
    },
    Known {
        id: "claude-fable-5",
        label: "Fable 5",
        description: "Fable 5 · Previous release",
        since: Some(Version(2, 1, 169)),
        ..OLD
    },
    Known {
        id: "claude-opus-4-8[1m]",
        label: "Opus 4.8 1M",
        description: "Opus 4.8 with 1M context window",
        can_skip_thinking: true,
        fast: true,
        ..OLD
    },
    Known {
        id: "claude-opus-4-8",
        label: "Opus 4.8",
        description: "Opus 4.8 · Previous release",
        context: SMALL,
        can_skip_thinking: true,
        fast: true,
        priority: 1,
        ..OLD
    },
    Known {
        id: "claude-sonnet-5-6",
        label: "Sonnet 5.6",
        description: "Sonnet 5.6 · Best for everyday tasks",
        since: Some(Version(2, 1, 354)),
        usual_level: "medium",
        ..NEW
    },
    Known {
        id: "claude-sonnet-5-5",
        label: "Sonnet 5.5",
        description: "Sonnet 5.5 · Previous release",
        since: Some(Version(2, 1, 284)),
        usual_level: "medium",
        ..OLD
    },
    Known {
        id: "claude-sonnet-5",
        label: "Sonnet 5",
        description: "Sonnet 5 · Previous release",
        context: SMALL,
        can_skip_thinking: true,
        ..OLD
    },
    Known {
        id: "claude-sonnet-5[1m]",
        label: "Sonnet 5 1M",
        description: "Sonnet 5 with 1M context window",
        can_skip_thinking: true,
        ..OLD
    },
    Known {
        id: "claude-opus-4-7[1m]",
        label: "Opus 4.7 1M",
        description: "Opus 4.7 with 1M context window",
        can_skip_thinking: true,
        fast: true,
        ..OLD
    },
    Known {
        id: "claude-opus-4-7",
        label: "Opus 4.7",
        description: "Opus 4.7 · Previous release",
        context: SMALL,
        can_skip_thinking: true,
        fast: true,
        ..OLD
    },
    Known {
        id: "claude-opus-4-6[1m]",
        label: "Opus 4.6 1M",
        description: "Opus 4.6 with 1M context window",
        levels: STANDARD,
        can_skip_thinking: true,
        fast: true,
        ..OLD
    },
    Known {
        id: "claude-opus-4-6",
        label: "Opus 4.6",
        description: "Opus 4.6 · Most capable for complex work",
        context: SMALL,
        levels: STANDARD,
        can_skip_thinking: true,
        fast: true,
        ..OLD
    },
    Known {
        id: "claude-sonnet-4-6[1m]",
        label: "Sonnet 4.6 1M",
        description: "Sonnet 4.6 with 1M context window",
        levels: STANDARD,
        can_skip_thinking: true,
        ..OLD
    },
    Known {
        id: "claude-sonnet-4-6",
        label: "Sonnet 4.6",
        description: "Sonnet 4.6 · Best for everyday tasks",
        context: SMALL,
        levels: STANDARD,
        can_skip_thinking: true,
        ..OLD
    },
    Known {
        id: "claude-haiku-5-5",
        label: "Haiku 5.5",
        description: "Haiku 5.5 · Fastest for quick answers",
        since: Some(Version(2, 1, 293)),
        usual_level: "medium",
        can_skip_thinking: true,
        ..NEW
    },
    Known {
        id: "claude-haiku-4-5",
        label: "Haiku 4.5",
        description: "Haiku 4.5 · Previous release",
        context: SMALL,
        levels: &[],
        ..OLD
    },
];

/// The name that Paseo's apps before 0.3 saved for Fable 5.
const OLD_NAME: (&str, &str) = ("claude-fable-5", "claude-fable-5[1m]");

fn by_id(id: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|known| known.id == id)
}

/// The model that people or Claude Code mean by `name`, such as "opus-5.6" or
/// "claude-opus-5-6-20261201".
fn named(name: &str) -> Option<&'static Known> {
    let name = name.trim();
    by_id(name).or_else(|| {
        let name = name.to_ascii_lowercase();
        let spelled = Spelled::parse(&name)?;
        spelled.rest.is_empty().then(|| spelled.known())?
    })
}

/// Like [`named`], but the name can have a cloud service's prefix and suffix.
fn named_anywhere(name: &str) -> Option<&'static Known> {
    named(name).or_else(|| {
        let name = name.to_ascii_lowercase();
        let at = name.match_indices("claude").map(|(at, _)| at);
        let mut spelled = at.filter_map(|at| Spelled::parse(&name[at..]));
        spelled.find_map(|spelled| {
            let large = spelled.large || name.contains("[1m]");
            Spelled { large, ..spelled }.known()
        })
    })
}

/// The parts of a model's name.
struct Spelled<'a> {
    family: &'a str,
    major: &'a str,
    minor: Option<&'a str>,
    /// Ends with "[1m]", for a context window of a million tokens.
    large: bool,
    rest: &'a str,
}

impl<'a> Spelled<'a> {
    fn parse(name: &'a str) -> Option<Self> {
        const FAMILIES: [&str; 5] = ["mythos", "fable", "opus", "sonnet", "haiku"];
        const GAP: [char; 3] = ['-', '_', ' '];
        let rest = match name.strip_prefix("claude") {
            Some(rest) => rest.strip_prefix(GAP)?,
            None => name,
        };
        let family = FAMILIES
            .into_iter()
            .find(|family| rest.starts_with(family))?;
        let (family, rest) = rest.split_at(family.len());
        let (major, mut rest) = number(rest.strip_prefix(GAP)?.trim_start_matches(GAP));
        if major.is_empty() {
            return None;
        }
        let mut minor = None;
        if let Some(after) = rest.strip_prefix(['-', '.'])
            && let (digits, after) = number(after)
            && !digits.is_empty()
            && digits.len() != 8
        {
            (minor, rest) = (Some(digits), after);
        }
        let mut large = false;
        let mut skip_size = |rest: &mut &'a str| {
            if let Some(after) = rest.strip_prefix("[1m]") {
                (large, *rest) = (true, after);
            }
        };
        skip_size(&mut rest);
        // The day of the release.
        if let Some(after) = rest.strip_prefix(GAP)
            && let (digits, after) = number(after.trim_start_matches(GAP))
            && digits.len() == 8
        {
            rest = after;
        }
        skip_size(&mut rest);
        Some(Self {
            family,
            major,
            minor,
            large,
            rest,
        })
    }

    fn known(&self) -> Option<&'static Known> {
        let mut id = format!("claude-{}-{}", self.family, self.major);
        if let Some(minor) = self.minor {
            id = format!("{id}-{minor}");
        }
        let large = self.large.then(|| by_id(&format!("{id}[1m]"))).flatten();
        large.or_else(|| by_id(&id))
    }
}

fn number(text: &str) -> (&str, &str) {
    let end = text.find(|c: char| !c.is_ascii_digit());
    text.split_at(end.unwrap_or(text.len()))
}

pub fn context_window(model: &str) -> Option<u64> {
    if model.trim().to_ascii_lowercase().ends_with("[1m]") {
        return Some(MILLION);
    }
    named_anywhere(model).map(|known| known.context)
}

/// Paseo's name for a model that Claude Code names.
pub fn id(model: &str) -> Option<&'static str> {
    named_anywhere(model).map(|known| known.id)
}

/// The name to show for a model that a helper has. Not every one of them is from Anthropic.
pub fn shown(model: &str) -> Option<String> {
    // Claude Code writes this on messages that no model said.
    let real = Some(model).filter(|model| *model != "<synthetic>")?;
    Some(
        named_anywhere(real)
            .map_or(real, |known| known.label)
            .into(),
    )
}

pub fn has_fast_mode(model: &str) -> bool {
    named(model).is_some_and(|known| known.fast)
}

pub fn has_ultracode(model: &str) -> bool {
    named_anywhere(model).is_some_and(|known| known.levels.contains(&"xhigh"))
}

/// Whether thinking can be switched off.
pub fn can_skip_thinking(model: &str) -> bool {
    named(model).is_some_and(|known| known.can_skip_thinking)
}

pub fn is_level(level: &str) -> bool {
    EXTRA_HIGH.contains(&level)
}

/// Whether ultracode is a setting beside the thinking level.
pub fn separate_ultracode(version: Option<Version>) -> bool {
    version.is_none_or(|version| version >= SEPARATE_ULTRACODE_SINCE)
}

/// The default for this version of Claude Code.
pub fn default_model(version: Option<Version>) -> Option<&'static str> {
    let mut best: Option<&Known> = None;
    for known in available(version) {
        if known.priority > best.map_or(0, |best| best.priority) {
            best = Some(known);
        }
    }
    best.map(|known| known.id)
}

fn available(version: Option<Version>) -> impl Iterator<Item = &'static Known> {
    let new_enough = move |since: Version| version.is_none_or(|version| version >= since);
    KNOWN
        .iter()
        .filter(move |known| known.since.is_none_or(new_enough))
}

fn levels(levels: &[&str], usual: &str, can_skip: bool, separate_ultracode: bool) -> Vec<Thinking> {
    let level = |id: &str, label: &str| Thinking {
        id: id.into(),
        label: label.into(),
        default: (id == usual).then_some(true),
        ..Thinking::default()
    };
    let mut out = vec![];
    if can_skip {
        out.push(level(NO_THINKING, "Off"));
    }
    for id in levels {
        let label = match *id {
            "low" => "Low",
            "medium" => "Medium",
            "high" => "High",
            "xhigh" => "Extra High",
            _ => "Max",
        };
        let mut level = level(id, label);
        if separate_ultracode && *id == "xhigh" {
            // For an app that saved the older choice.
            let replaced = ("replacesThinkingOptionId".into(), ULTRACODE.into());
            level.metadata = Map::from_iter([replaced]);
        }
        out.push(level);
    }
    if !separate_ultracode && levels.contains(&"xhigh") {
        out.push(level(ULTRACODE, "Ultra Code"));
    }
    out
}

/// `None` if the model has no choice, or is not listed here.
pub fn usual_level(model: &str) -> Option<&'static str> {
    let known = named(model).filter(|known| !known.levels.is_empty());
    known.map(|known| known.usual_level)
}

/// How hard a model can think that the user named. `None` if it has no choice.
pub fn thinking(model: &str) -> Option<Levels> {
    let (all, usual) = match named(model) {
        Some(known) => (
            levels(
                known.levels,
                known.usual_level,
                known.can_skip_thinking,
                true,
            ),
            known.usual_level,
        ),
        None if has_ultracode(model) => (levels(EXTRA_HIGH, USUAL_LEVEL, false, true), USUAL_LEVEL),
        None => (levels(STANDARD, USUAL_LEVEL, false, true), USUAL_LEVEL),
    };
    (!all.is_empty()).then(|| Levels {
        all,
        usual: Some(usual.into()),
    })
}

/// The models that a version of Claude Code can use, and then those of the user's own settings.
pub fn offered(version: Option<Version>, own: Vec<(String, &'static str)>) -> Vec<Model> {
    let default = default_model(version);
    let separate = separate_ultracode(version);
    let mut models = vec![];
    for known in available(version) {
        let is_default = Some(known.id) == default;
        let (new_name, old_name) = OLD_NAME;
        let mut model = Model {
            id: known.id.into(),
            label: known.label.into(),
            description: Some(known.description.into()),
            default: is_default.then_some(true),
            older: known.older && !is_default,
            context_window: Some(known.context),
            thinking: levels(
                known.levels,
                known.usual_level,
                known.can_skip_thinking,
                separate,
            ),
            default_thinking: (!known.levels.is_empty()).then(|| known.usual_level.into()),
            ..Model::default()
        };
        if known.id != new_name {
            models.push(model);
            continue;
        }
        let alias = Model {
            id: old_name.into(),
            retired: true,
            ..model.clone()
        };
        model.aliases = vec![old_name.into()];
        models.extend([model, alias]);
    }
    for (id, key) in own {
        let description = Some(format!("From Claude settings.json {key}"));
        if let Some(model) = models.iter_mut().find(|model| model.id == id) {
            if model.retired {
                model.retired = false;
                model.label = id;
                model.description = description;
            }
            continue;
        }
        let Levels { all, usual } = thinking(&id).unwrap_or_default();
        models.push(Model {
            label: id.clone(),
            id,
            description,
            thinking: all,
            default_thinking: usual,
            ..Model::default()
        });
    }
    models
}

/// The models that the user named in Claude Code's own settings, each with the setting's name.
/// Nothing else in that file is looked at.
pub async fn own(folder: &Path) -> Vec<(String, &'static str)> {
    let settings = match tokio::fs::read(folder.join("settings.json")).await {
        Ok(text) => serde_json::from_slice(&text).unwrap_or_else(|error| {
            tracing::debug!(%error, "Claude's settings cannot be read");
            Value::Null
        }),
        Err(_) => return vec![],
    };
    own_in(&settings)
}

fn own_in(settings: &Value) -> Vec<(String, &'static str)> {
    const KEYS: [(&str, &str); 7] = [
        ("/model", "model"),
        ("/env/ANTHROPIC_MODEL", "env.ANTHROPIC_MODEL"),
        (
            "/env/ANTHROPIC_SMALL_FAST_MODEL",
            "env.ANTHROPIC_SMALL_FAST_MODEL",
        ),
        (
            "/env/ANTHROPIC_DEFAULT_FABLE_MODEL",
            "env.ANTHROPIC_DEFAULT_FABLE_MODEL",
        ),
        (
            "/env/ANTHROPIC_DEFAULT_OPUS_MODEL",
            "env.ANTHROPIC_DEFAULT_OPUS_MODEL",
        ),
        (
            "/env/ANTHROPIC_DEFAULT_SONNET_MODEL",
            "env.ANTHROPIC_DEFAULT_SONNET_MODEL",
        ),
        (
            "/env/ANTHROPIC_DEFAULT_HAIKU_MODEL",
            "env.ANTHROPIC_DEFAULT_HAIKU_MODEL",
        ),
    ];
    let mut found: Vec<(String, &'static str)> = vec![];
    for (place, key) in KEYS {
        let id = settings.pointer(place).and_then(Value::as_str);
        let id = id.unwrap_or_default().trim();
        if !id.is_empty() && found.iter().all(|(known, _)| known != id) {
            found.push((id.into(), key));
        }
    }
    found
}

/// What Claude Code needs for a thinking level.
pub fn thinking_options(model: &str, level: Option<&str>) -> Result<Value, String> {
    let adaptive = json!({ "type": "adaptive", "display": "summarized" });
    Ok(match level {
        Some(NO_THINKING) if can_skip_thinking(model) => {
            json!({ "thinking": { "type": "disabled" } })
        }
        Some(NO_THINKING) => {
            let model = if model.is_empty() { "default" } else { model };
            return Err(format!(
                "Thinking option 'off' is not available for model '{model}'"
            ));
        }
        Some(ULTRACODE) => json!({ "thinking": adaptive, "effort": "xhigh" }),
        Some(level) if is_level(level) => json!({ "thinking": adaptive, "effort": level }),
        _ => json!({}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_known_by_every_spelling() {
        let id = |name| named(name).map(|known| known.id);
        assert_eq!(id("claude-opus-5-6"), Some("claude-opus-5-6"));
        assert_eq!(id("Opus 5.6"), Some("claude-opus-5-6"));
        assert_eq!(id("claude-opus-5-6-20261201"), Some("claude-opus-5-6"));
        assert_eq!(id("claude-opus-5-20260601"), Some("claude-opus-5"));
        assert_eq!(id("claude-opus-4-8[1m]"), Some("claude-opus-4-8[1m]"));
        assert_eq!(id("claude-opus-5-6[1m]"), Some("claude-opus-5-6"));
        assert_eq!(id("us.anthropic.claude-opus-4-8-v1:0"), None);
        assert_eq!(id("glm-5"), None);
        let anywhere = |name| named_anywhere(name).map(|known| known.id);
        assert_eq!(
            anywhere("us.anthropic.claude-opus-4-8-v1:0"),
            Some("claude-opus-4-8")
        );
        assert_eq!(context_window("something[1m]"), Some(MILLION));
        assert_eq!(context_window("glm-5"), None);
    }

    #[test]
    fn an_older_claude_code_gets_the_models_it_can_use() {
        let models = offered(Some(Version(2, 1, 283)), vec![]);
        let default = models.iter().find(|model| model.is_default()).unwrap();
        assert_eq!(default.id, "claude-opus-5-5");
        assert!(!default.older);
        assert!(models.iter().all(|model| model.id != "claude-opus-5-6"));
        assert_eq!(default.thinking.last().unwrap().id, ULTRACODE);
        let newest = offered(None, vec![]);
        assert_eq!(newest[0].id, "claude-opus-5-6");
        assert_eq!(newest[0].default_thinking.as_deref(), Some("medium"));
        assert_eq!(
            newest[0].thinking[3].metadata["replacesThinkingOptionId"],
            ULTRACODE
        );
    }

    #[test]
    fn the_users_own_models_come_last_and_only_once() {
        let settings = json!({
            "model": "claude-fable-5[1m]",
            "env": { "ANTHROPIC_MODEL": "glm-5", "ANTHROPIC_DEFAULT_OPUS_MODEL": "glm-5" },
        });
        let own = own_in(&settings);
        assert_eq!(own.len(), 2);
        let models = offered(None, own);
        let alias = models
            .iter()
            .find(|model| model.id == "claude-fable-5[1m]")
            .unwrap();
        assert!(!alias.retired);
        let last = models.last().unwrap();
        assert_eq!(last.id, "glm-5");
        assert_eq!(
            last.description.as_deref(),
            Some("From Claude settings.json env.ANTHROPIC_MODEL")
        );
        assert_eq!(last.thinking.len(), 4);
    }

    #[test]
    fn thinking_is_only_switched_off_where_that_is_possible() {
        assert!(thinking_options("claude-opus-5-6", Some("off")).is_err());
        let off = thinking_options("claude-haiku-5-5", Some("off")).unwrap();
        assert_eq!(off, json!({ "thinking": { "type": "disabled" } }));
        assert_eq!(thinking_options("x", None).unwrap(), json!({}));
        assert_eq!(thinking_options("x", Some("low")).unwrap()["effort"], "low");
    }
}
