//! The user's profiles for new agents. Older clients and files name some of the fields differently.

use serde_json::{Map, Value};

use crate::adapters::{claude, codex};
use crate::providers::ProviderError;

type Fields = Map<String, Value>;

const OPTIONS: &str = "options";
/// The older name of the options.
const FEATURES: &str = "featureValues";
const PROMPT: &str = "systemPrompt";
const THINKING: &str = "thinkingOptionId";

/// A profile from the user's file. One that makes no sense stays as it is, and is refused when an
/// agent is made from it.
pub fn stored(profile: Value, providers: &Value) -> Value {
    let Value::Object(mut fields) = profile else {
        return profile;
    };
    let base = base_of(&fields, providers);
    let mut options = taken(&mut fields, FEATURES);
    let _ = modern(&base, &mut options);
    let mut own = taken(&mut fields, OPTIONS);
    let _ = modern(&base, &mut own);
    options.extend(own);
    finish(fields, options, &base)
}

/// A profile that a client wrote. `held` are the present ones.
pub fn written(profile: Value, providers: &Value, held: &[Value]) -> Result<Value, ProviderError> {
    let Value::Object(mut fields) = profile else {
        return Ok(profile);
    };
    let base = base_of(&fields, providers);
    let held = held
        .iter()
        .find(|held| Some(&held["id"]) == fields.get("id"));
    let mut patch = taken(&mut fields, FEATURES);
    modern(&base, &mut patch)?;
    let mut options = if fields.contains_key(OPTIONS) {
        taken(&mut fields, OPTIONS)
    } else {
        // Older clients do not know options, so they cannot mean to remove any.
        let held = held.filter(|held| Some(&held["provider"]) == fields.get("provider"));
        let held = held.and_then(|held| held[OPTIONS].as_object());
        held.cloned().unwrap_or_default()
    };
    modern(&base, &mut options)?;
    for (name, value) in patch {
        if value.is_null() {
            options.shift_remove(&name);
        } else {
            options.insert(name, value);
        }
    }
    // Neither do they know the instructions. An empty text removes them.
    if !fields.contains_key(PROMPT)
        && let Some(text) = held.and_then(|held| held.get(PROMPT))
    {
        fields.insert(PROMPT.into(), text.clone());
    }
    Ok(finish(fields, options, &base))
}

fn finish(mut fields: Fields, mut options: Fields, base: &str) -> Value {
    if base == claude::ID
        && fields
            .get(THINKING)
            .is_some_and(|level| level == "ultracode")
    {
        fields.insert(THINKING.into(), "xhigh".into());
        options.entry("ultracode").or_insert(true.into());
    }
    if !options.is_empty() {
        fields.insert(OPTIONS.into(), options.into());
    }
    if let Some(text) = fields.get(PROMPT).and_then(Value::as_str) {
        let text = text.trim().to_owned();
        if text.is_empty() {
            fields.shift_remove(PROMPT);
        } else {
            fields.insert(PROMPT.into(), text.into());
        }
    }
    fields.into()
}

fn taken(fields: &mut Fields, name: &str) -> Fields {
    match fields.shift_remove(name) {
        Some(Value::Object(options)) => options,
        _ => Fields::new(),
    }
}

fn modern(base: &str, options: &mut Fields) -> Result<(), ProviderError> {
    if base == codex::ID {
        codex::rename_speed(options)?;
    }
    Ok(())
}

/// The provider that the profile's one is made of in the end.
fn base_of(profile: &Fields, providers: &Value) -> String {
    let mut seen = vec![];
    let mut id = profile.get("provider").and_then(Value::as_str);
    while let Some(now) = id {
        seen.push(now);
        let next = providers[now]["extends"].as_str();
        match next.filter(|next| !next.is_empty() && !seen.contains(next)) {
            None => return now.into(),
            next => id = next,
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn older_names_in_the_file_become_options() {
        let providers = json!({ "own": { "extends": "codex" } });
        let profile = json!({
            "id": "p", "provider": "own", "systemPrompt": " be brief ",
            "featureValues": { "fast_mode": true, "plan_mode": true },
            "options": { "plan_mode": false },
        });
        let expected = json!({
            "id": "p", "provider": "own", "systemPrompt": "be brief",
            "options": { "plan_mode": false, "service_tier": "fast" },
        });
        let seen = stored(profile, &providers);
        assert_eq!(seen, expected);
        let profile = json!({ "id": "q", "provider": "claude", "thinkingOptionId": "ultracode" });
        let expected = json!({
            "id": "q", "provider": "claude", "thinkingOptionId": "xhigh",
            "options": { "ultracode": true },
        });
        assert_eq!(stored(profile, &providers), expected);
    }

    #[test]
    fn an_older_client_keeps_what_it_does_not_know() {
        let held = [json!({
            "id": "p", "provider": "codex", "systemPrompt": "be brief",
            "options": { "sandbox_mode": "read-only", "plan_mode": true },
        })];
        let write = |profile| written(profile, &json!({}), &held).unwrap();
        let older =
            json!({ "id": "p", "provider": "codex", "featureValues": { "plan_mode": null } });
        let expected = json!({
            "id": "p", "provider": "codex", "systemPrompt": "be brief",
            "options": { "sandbox_mode": "read-only" },
        });
        assert_eq!(write(older), expected);
        // Another provider has other options.
        let moved = json!({ "id": "p", "provider": "claude", "systemPrompt": " " });
        assert_eq!(write(moved), json!({ "id": "p", "provider": "claude" }));
        let emptied = json!({ "id": "p", "provider": "codex", "options": {} });
        assert_eq!(write(emptied).get("options"), None);
    }

    #[test]
    fn a_client_hears_that_an_option_makes_no_sense() {
        let profile =
            json!({ "id": "p", "provider": "codex", "featureValues": { "fast_mode": "yes" } });
        let refused = written(profile, &json!({}), &[]).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "Codex fast_mode must be true, false or null"
        );
    }
}
