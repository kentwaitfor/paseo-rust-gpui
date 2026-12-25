//! What Claude Code offers to choose from, and what each choice means in its own words.

use std::fmt;
use std::path::{Path, PathBuf};

use paseo_core::agents::{Config, Mode, Setting};
use serde_json::{Map, Value, json};

use super::models;
use crate::adapters::program::Launch;
use crate::providers::ProviderError;

/// The mode of an agent for which nobody chose one.
pub const DEFAULT_MODE: &str = "default";
pub const FAST: &str = "fast_mode";

/// Each with its name, what it does, its icon and how much it allows.
const MODES: [(&str, &str, &str, &str, &str); 5] = [
    (
        "plan",
        "Plan Mode",
        "Analyze the codebase without executing tools or edits",
        "ShieldEllipsis",
        "planning",
    ),
    (
        "default",
        "Always Ask",
        "Prompts for permission the first time a tool is used",
        "Shield",
        "safe",
    ),
    (
        "acceptEdits",
        "Accept File Edits",
        "Automatically approves edit-focused tools without prompting",
        "ShieldPlus",
        "moderate",
    ),
    (
        "auto",
        "Auto mode",
        "Uses a model classifier to review permission prompts automatically",
        "ShieldCheck",
        "moderate",
    ),
    (
        "bypassPermissions",
        "Bypass",
        "Skip all permission prompts (use with caution)",
        "ShieldOff",
        "dangerous",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl fmt::Display for Version {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(to, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl Version {
    /// The same, but only if the text names Claude Code. A program that starts Claude Code can
    /// print a version of its own.
    pub fn of_claude_itself(printed: &str) -> Option<Self> {
        let printed = printed.to_ascii_lowercase();
        let mut parts = printed.split("(claude code)").collect::<Vec<_>>();
        parts.pop();
        parts.into_iter().find_map(|before| {
            let word = before.trim_end();
            let is_apart = word.len() < before.len();
            let word = word.rsplit(|c: char| c.is_whitespace()).next()?;
            Self::parse(word).filter(|_| is_apart)
        })
    }

    /// Reads what `claude --version` prints, such as "2.1.354 (Claude Code)".
    pub fn parse(printed: &str) -> Option<Self> {
        let words = printed.split(|c: char| !c.is_ascii_digit() && c != '.');
        let mut versions = words.filter_map(|word| {
            let mut parts = word.split('.').map(|part| part.parse().ok());
            let mut next = || parts.next()?;
            Some(Self(next()?, next()?, next()?))
        });
        versions.next()
    }
}

pub fn modes() -> Vec<Mode> {
    let mode = |(id, label, description, icon, tier): (&str, &str, &str, &str, &str)| Mode {
        id: id.into(),
        label: label.into(),
        description: Some(description.into()),
        icon: Some(icon.into()),
        color_tier: Some(tier.into()),
        permission_tier: Some(tier.into()),
        unattended: (tier == "dangerous").then_some(true),
    };
    MODES.into_iter().map(mode).collect()
}

pub fn is_mode(id: &str) -> bool {
    MODES.iter().any(|mode| mode.0 == id)
}

pub fn mode_label(id: &str) -> &str {
    let known = MODES.iter().find(|mode| mode.0 == id);
    known.map_or(id, |mode| mode.1)
}

pub fn check_mode(id: &str) -> Result<(), ProviderError> {
    if is_mode(id) {
        return Ok(());
    }
    let valid = MODES.map(|mode| mode.0).join(", ");
    Err(ProviderError(format!(
        "Invalid mode '{id}' for Claude provider. Valid modes: {valid}"
    )))
}

pub fn settings(model: &str, version: Option<Version>) -> Vec<Setting> {
    let mut settings = vec![];
    if models::has_fast_mode(model) {
        settings.push(Setting::Toggle {
            key: FAST.into(),
            label: "Fast".into(),
            description: Some("Lower latency responses at higher token cost".into()),
            tooltip: Some("Toggle fast mode".into()),
            icon: Some("zap".into()),
        });
    }
    if models::separate_ultracode(version) && models::has_ultracode(model) {
        settings.push(Setting::Toggle {
            key: models::ULTRACODE.into(),
            label: "Ultracode".into(),
            description: Some("Let Claude plan workflows for substantive tasks".into()),
            tooltip: None,
            icon: Some("Workflow".into()),
        });
    }
    settings
}

/// Where Claude Code keeps its settings and conversations.
pub fn folder(launch: &Launch) -> Option<PathBuf> {
    let chosen = launch.variable("CLAUDE_CONFIG_DIR").map(PathBuf::from);
    chosen.or_else(|| Some(std::env::home_dir()?.join(".claude")))
}

/// Where Claude Code looks for its updates. Nothing else in its settings is looked at.
pub async fn update_channel(folder: Option<&Path>) -> &'static str {
    let settings = match folder {
        Some(folder) => tokio::fs::read(folder.join("settings.json")).await.ok(),
        None => None,
    };
    let settings: Value = settings
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default();
    match settings["autoUpdatesChannel"].as_str() {
        Some("stable") => "stable",
        Some("rc") => "rc",
        _ => "latest",
    }
}

/// The options for the Agent SDK, apart from the system prompt, the mode, the conversation and what only the helper
/// can add.
pub fn options(
    cwd: &str,
    config: &Config,
    version: Option<Version>,
) -> Result<Value, ProviderError> {
    let own = config.provider_options.clone().unwrap_or_default();
    let mut options = json!({
        "cwd": cwd,
        "includePartialMessages": true,
        // Without this the user could not switch to that mode later.
        "allowDangerouslySkipPermissions": true,
        "settingSources": ["user", "project", "local"],
        "enableFileCheckpointing": true,
    });
    let mut add = |more: Value| {
        if let (Some(options), Value::Object(more)) = (options.as_object_mut(), more) {
            options.extend(more);
        }
    };
    let name = config.model.as_deref().unwrap_or_default();
    add(models::thinking_options(name, config.thinking.as_deref()).map_err(ProviderError)?);
    if let Some(model) = &config.model {
        add(json!({ "model": model }));
    }
    let mut passed_on = own.clone();
    passed_on.remove(FAST);
    passed_on.remove(models::ULTRACODE);
    add(passed_on.into());

    if let Value::Object(flags) = flags(config, version) {
        let settings = own.get("settings").and_then(Value::as_object);
        let mut settings = settings.cloned().unwrap_or_default();
        settings.extend(flags);
        add(json!({ "settings": settings }));
    }
    let arguments = own.get("extraArgs").and_then(Value::as_object);
    let mut arguments = arguments.cloned().unwrap_or_default();
    arguments.insert("replay-user-messages".into(), Value::Null);
    add(json!({
        "extraArgs": arguments,
        "forwardSubagentText": true,
        // Stopping a turn leaves the work in the background alone.
        "perTaskStopAffordance": true,
    }));
    Ok(options)
}

/// Settings that Claude Code takes for this conversation only. `null` if there are none.
pub fn flags(config: &Config, version: Option<Version>) -> Value {
    let mut flags = Map::new();
    if models::has_fast_mode(config.model.as_deref().unwrap_or_default()) {
        let fast = own(config, FAST) == Some(true);
        flags.insert("fastMode".into(), fast.into());
    }
    if let Some(ultracode) = ultracode(config, version) {
        flags.insert("ultracode".into(), ultracode.into());
    }
    if flags.is_empty() {
        return Value::Null;
    }
    flags.into()
}

fn own(config: &Config, name: &str) -> Option<bool> {
    config.provider_options.as_ref()?.get(name)?.as_bool()
}

/// Whether Claude plans workflows. `None` leaves it to the user's own settings.
pub fn ultracode(config: &Config, version: Option<Version>) -> Option<bool> {
    let model = config.model.as_deref().unwrap_or_default();
    let chosen = own(config, models::ULTRACODE);
    let level = config.thinking.as_deref();
    if models::separate_ultracode(version) {
        let possible = level == Some(models::ULTRACODE) || models::has_ultracode(model);
        chosen.map(|chosen| chosen && possible)
    } else if level == Some(models::ULTRACODE) {
        Some(true)
    } else {
        chosen.map(|chosen| chosen && level == Some("xhigh"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_found_in_what_claude_prints() {
        let own = |printed| Version::of_claude_itself(printed).map(|version| version.to_string());
        assert_eq!(
            own("tool 1.0.0\n2.1.354 (Claude Code)\n").as_deref(),
            Some("2.1.354")
        );
        assert_eq!(own("tool 1.0.0"), None);
        let known = Some(Version(2, 1, 354));
        assert_eq!(Version::parse("2.1.354 (Claude Code)\n"), known);
        assert_eq!(Version::parse("claude v2.1.354"), known);
        assert_eq!(Version::parse("next"), None);
    }

    #[tokio::test]
    async fn updates_come_from_the_channel_in_the_settings() {
        let folder = crate::adapters::files::TestFolder::new();
        let channel = async |settings: &str| {
            std::fs::write(folder.0.join("settings.json"), settings).unwrap();
            update_channel(Some(&folder.0)).await
        };
        assert_eq!(
            channel(r#"{"autoUpdatesChannel":"stable"}"#).await,
            "stable"
        );
        assert_eq!(channel(r#"{"autoUpdatesChannel":"rc"}"#).await, "rc");
        assert_eq!(channel(r#"{"autoUpdatesChannel":"../x"}"#).await, "latest");
        assert_eq!(channel("[]").await, "latest");
        assert_eq!(channel("{").await, "latest");
        assert_eq!(update_channel(None).await, "latest");
    }

    #[test]
    fn only_known_modes_are_taken() {
        assert!(check_mode("auto").is_ok());
        assert_eq!(
            check_mode("yolo").unwrap_err().0,
            "Invalid mode 'yolo' for Claude provider. Valid modes: plan, default, acceptEdits, \
             auto, bypassPermissions"
        );
    }

    #[test]
    fn the_users_settings_become_claudes_own() {
        let own = json!({ "fast_mode": true, "ultracode": true, "maxTurns": 3,
                          "settings": { "theme": "dark" } });
        let mut config = Config {
            model: Some("claude-opus-5-6".into()),
            thinking: Some("low".into()),
            provider_options: own.as_object().cloned(),
            ..Config::default()
        };
        let options = super::options("/w", &config, None).unwrap();
        let settings = json!({ "theme": "dark", "fastMode": true, "ultracode": true });
        assert_eq!(options["settings"], settings);
        assert_eq!(options["maxTurns"], 3);
        assert_eq!(options["effort"], "low");
        assert_eq!(options.get("fast_mode"), None);
        // This model has neither.
        config.model = Some("claude-haiku-4-5".into());
        let options = super::options("/w", &config, None).unwrap();
        assert_eq!(
            options["settings"],
            json!({ "theme": "dark", "ultracode": false })
        );
    }
}
