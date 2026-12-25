//! What a change to a conversation means to Claude Code. Some settings it takes while it runs, and
//! others only when it starts.

use paseo_core::agents::{Change, Config, patch};
use serde_json::{Map, Value, json};

use super::setup::{self, FAST, Version};
use super::{ID, models};
use crate::providers::{ProviderError, refuse_fixed_options};

#[derive(Debug, Default, PartialEq)]
pub struct Effect {
    /// Settings for the Claude Code that runs.
    pub flags: Map<String, Value>,
    /// Claude Code has to start again before the next message.
    pub restart: bool,
    /// See [`crate::providers::Changed::besides`].
    pub besides: Vec<Change>,
}

fn options(config: &mut Config) -> &mut Map<String, Value> {
    config.provider_options.get_or_insert_default()
}

fn is_on(config: &Config, name: &str) -> bool {
    let options = config.provider_options.as_ref();
    options.and_then(|options| options.get(name)) == Some(&Value::Bool(true))
}

/// Sets an option that the user did not name.
fn set(config: &mut Config, name: &str, value: bool) -> Change {
    options(config).insert(name.into(), value.into());
    Change::Options(Map::from_iter([(name.into(), value.into())]))
}

/// What else the options become when a conversation is opened with them.
pub fn settle(config: &mut Config) -> Map<String, Value> {
    let model = config.model.as_deref().unwrap_or_default();
    if !is_on(config, FAST) || models::has_fast_mode(model) {
        return Map::new();
    }
    // Not taken away, because then the user's usual choice would count again.
    let settled = Map::from_iter([(FAST.into(), false.into())]);
    options(config).extend(settled.clone());
    settled
}

pub fn model(config: &mut Config, model: Option<&str>, version: Option<Version>) -> Effect {
    let mut effect = Effect::default();
    let before = setup::ultracode(config, version);
    config.model = model.map(str::to_owned);
    let name = model.unwrap_or_default();
    if config.thinking.as_deref() == Some(models::NO_THINKING) && !models::can_skip_thinking(name) {
        config.thinking = models::usual_level(name).map(str::to_owned);
        effect.restart = true;
        let level = Change::Thinking(config.thinking.clone());
        effect.besides.push(level);
    }
    let after = setup::ultracode(config, version);
    if before != after && options(config).contains_key(models::ULTRACODE) {
        let on = after.unwrap_or(false);
        effect.flags.insert("ultracode".into(), on.into());
    }
    if is_on(config, FAST) {
        let possible = models::has_fast_mode(name);
        effect.flags.insert("fastMode".into(), possible.into());
        if !possible {
            // Not taken away, because then the user's usual choice would count again.
            effect.besides.push(set(config, FAST, false));
        }
    }
    effect
}

pub fn thinking(
    config: &mut Config,
    level: Option<&str>,
    version: Option<Version>,
) -> Result<Effect, ProviderError> {
    let mut effect = Effect::default();
    let level = level.filter(|level| !level.trim().is_empty() && *level != "default");
    let special = [models::NO_THINKING, models::ULTRACODE];
    if let Some(level) = level.filter(|level| !models::is_level(level) && !special.contains(level))
    {
        return Err(ProviderError(format!("Unknown thinking option: {level}")));
    }
    let model = config.model.as_deref().unwrap_or_default();
    models::thinking_options(model, level).map_err(ProviderError)?;
    let separate = models::separate_ultracode(version);
    let ultracode = level == Some(models::ULTRACODE);
    // Newer versions have a setting for it, beside the level.
    let level = if ultracode && separate {
        Some("xhigh")
    } else {
        level
    };
    let before = std::mem::replace(&mut config.thinking, level.map(str::to_owned));
    effect
        .besides
        .push(Change::Thinking(config.thinking.clone()));
    if ultracode {
        effect.besides.push(set(config, models::ULTRACODE, true));
    } else if !separate && is_on(config, models::ULTRACODE) {
        effect.besides.push(set(config, models::ULTRACODE, false));
        effect.restart = true;
    }
    let is_level = |level: Option<&str>| level.is_some_and(models::is_level);
    match level {
        Some(level) if !ultracode && !effect.restart && is_level(before.as_deref()) => {
            effect.flags.insert("effortLevel".into(), level.into());
            if let Some(on) = setup::ultracode(config, version) {
                effect.flags.insert("ultracode".into(), on.into());
            }
            effect.restart = !is_level(Some(level));
        }
        _ => effect.restart = true,
    }
    if effect.restart {
        effect.flags.clear();
    }
    Ok(effect)
}

pub fn provider_options(
    config: &mut Config,
    new: &Map<String, Value>,
    version: Option<Version>,
    running: bool,
) -> Result<Effect, ProviderError> {
    let before = options(config).clone();
    if running {
        let value = |name: &str| before.get(name).unwrap_or(&Value::Null);
        let fixed = |(name, new): &(&String, &Value)| {
            ![FAST, models::ULTRACODE].contains(&name.as_str()) && value(name) != *new
        };
        refuse_fixed_options(ID, new.iter().filter(fixed).map(|(name, _)| name))?;
    }
    let mut after = before.clone();
    patch(&mut after, new);
    super::options::check(&after)?;
    let on = |options: &Map<_, _>, name: &str| options.get(name).and_then(Value::as_bool);
    let model = config.model.as_deref().unwrap_or_default();
    let name = if model.is_empty() { "default" } else { model };
    let refuse = |why: String| Err(ProviderError(why));
    let mut effect = Effect::default();

    let fast = on(&after, FAST) == Some(true);
    if fast && !models::has_fast_mode(model) {
        return refuse(format!(
            "Claude fast mode is not available for model '{name}'"
        ));
    }
    if fast != (on(&before, FAST) == Some(true)) {
        effect.flags.insert("fastMode".into(), fast.into());
    }
    let ultracode = on(&after, models::ULTRACODE);
    if ultracode != on(&before, models::ULTRACODE) {
        if !models::separate_ultracode(version) {
            return refuse("The Ultracode toggle requires Claude Code 2.1.284 or later".into());
        }
        if running && ultracode.is_none() {
            return refuse("Close the agent to reset Ultracode to Claude's default".into());
        }
        if ultracode == Some(true) && !models::has_ultracode(model) {
            return refuse(format!(
                "Claude Ultracode is not available for model '{name}'"
            ));
        }
        let ultracode = json!(ultracode.unwrap_or(false));
        effect.flags.insert("ultracode".into(), ultracode);
    }
    config.provider_options = Some(after);
    Ok(effect)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPUS: &str = "claude-opus-5-6";
    const HAIKU: &str = "claude-haiku-4-5";
    const OLD: Option<Version> = Some(Version(2, 1, 283));

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    fn config(thinking: Option<&str>, options: Value) -> Config {
        Config {
            model: Some(OPUS.into()),
            thinking: thinking.map(str::to_owned),
            provider_options: Some(map(options)),
            ..Config::default()
        }
    }

    #[test]
    fn a_new_level_needs_no_restart_if_claude_had_one() {
        let mut config = config(Some("low"), json!({ "ultracode": true }));
        let effect = thinking(&mut config, Some("max"), None).unwrap();
        assert_eq!(
            effect.flags,
            map(json!({ "effortLevel": "max", "ultracode": true }))
        );
        assert!(!effect.restart);
        for level in [None, Some("default"), Some("low")] {
            let effect = thinking(&mut config, level, None).unwrap();
            assert!(effect.restart && effect.flags.is_empty());
        }
        assert_eq!(config.thinking.as_deref(), Some("low"));
    }

    #[test]
    fn a_level_that_the_model_does_not_have_changes_nothing() {
        let mut config = config(Some("low"), json!({}));
        let before = config.clone();
        let error =
            |level: &str, config: &mut Config| thinking(config, Some(level), None).unwrap_err().0;
        assert_eq!(
            error("silly", &mut config),
            "Unknown thinking option: silly"
        );
        assert_eq!(
            error("off", &mut config),
            "Thinking option 'off' is not available for model 'claude-opus-5-6'"
        );
        assert_eq!(config, before);
    }

    #[test]
    fn ultracode_is_a_level_or_a_setting() {
        let on = Change::Options(map(json!({ "ultracode": true })));
        let mut new = config(None, json!({}));
        let effect = thinking(&mut new, Some("ultracode"), None).unwrap();
        let level = Change::Thinking(Some("xhigh".into()));
        assert_eq!(
            (effect.besides, effect.restart),
            (vec![level, on.clone()], true)
        );

        let mut old = config(None, json!({}));
        let effect = thinking(&mut old, Some("ultracode"), OLD).unwrap();
        let level = Change::Thinking(Some("ultracode".into()));
        assert_eq!(effect.besides, [level, on]);
        thinking(&mut old, Some("low"), OLD).unwrap();
        assert_eq!(
            old.provider_options,
            Some(map(json!({ "ultracode": false })))
        );
    }

    #[test]
    fn a_model_without_a_setting_switches_it_off() {
        let mut config = config(None, json!({ "fast_mode": true, "ultracode": true }));
        let effect = model(&mut config, Some(HAIKU), None);
        assert_eq!(
            effect.flags,
            map(json!({ "ultracode": false, "fastMode": false }))
        );
        let off = Change::Options(map(json!({ "fast_mode": false })));
        assert_eq!((effect.besides, effect.restart), (vec![off], false));
        // Ultracode comes back with the model, and the fast mode, which costs more, does not.
        let effect = model(&mut config, Some(OPUS), None);
        assert_eq!(effect.flags, map(json!({ "ultracode": true })));
    }

    #[test]
    fn a_conversation_opens_without_the_fast_mode_if_the_model_has_none() {
        let mut config = config(None, json!({ "fast_mode": true }));
        assert_eq!(settle(&mut config), Map::new());
        config.model = Some(HAIKU.into());
        let off = map(json!({ "fast_mode": false }));
        assert_eq!(settle(&mut config), off);
        assert_eq!(config.provider_options, Some(off));
        assert_eq!(settle(&mut config), Map::new());
    }

    #[test]
    fn a_model_that_always_thinks_gets_its_usual_level() {
        let mut config = config(Some("off"), json!({}));
        let effect = model(&mut config, Some(OPUS), None);
        let level = Change::Thinking(Some("medium".into()));
        assert_eq!((effect.besides, effect.restart), (vec![level], true));
    }

    #[test]
    fn a_running_claude_takes_only_some_options() {
        let mut config = config(None, json!({ "additionalDirectories": ["/2"] }));
        let mut change = |new, running| {
            let effect = provider_options(&mut config, &map(new), None, running);
            effect.map(|effect| effect.flags).map_err(|error| error.0)
        };
        let fast = change(
            json!({ "fast_mode": true, "additionalDirectories": ["/2"] }),
            true,
        );
        assert_eq!(fast, Ok(map(json!({ "fastMode": true }))));
        assert_eq!(
            change(json!({ "additionalDirectories": ["/3"] }), false),
            Ok(Map::new())
        );
        assert_eq!(
            change(json!({ "additionalDirectories": ["/4"] }), true).unwrap_err(),
            "Invalid providerOptions for 'claude': providerOptions.additionalDirectories: cannot change on a \
             running session; it applies when the agent is opened"
        );
        assert!(change(json!({ "ultracode": true }), true).is_ok());
        assert!(change(json!({ "ultracode": null }), true).is_err());
        assert!(change(json!({ "ultracode": null }), false).is_ok());
        assert!(change(json!({ "fast_mode": "yes" }), false).is_err());
    }
}
