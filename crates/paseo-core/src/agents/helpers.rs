//! Which models do small work for the daemon itself, such as finding a name.

use super::Model;

/// A part of a model's name, and how hard the model should think.
pub type Hint = (&'static str, Option<&'static str>);

/// A provider that is switched on, and its models. There are none if it is not installed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offer {
    pub provider: String,
    pub models: Vec<Model>,
}

/// Who does the work. The provider decides what is `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Helper {
    pub provider: String,
    pub model: Option<String>,
    pub thinking: Option<String>,
}

/// The helpers to try, in order. If the user chose some, no others count. `usual` are the ones that
/// fit best otherwise, and `current` is what the user works with now.
pub fn helpers(
    offers: &[Offer],
    chosen: &[Helper],
    usual: &[Hint],
    current: Option<&Helper>,
) -> Vec<Helper> {
    let mut found: Vec<Helper> = vec![];
    let mut add = |helper: Option<Helper>| {
        if let Some(helper) = helper.filter(|helper| !found.contains(helper)) {
            found.push(helper);
        }
    };
    if chosen.is_empty() {
        for (part, thinking) in usual {
            add(small(offers, part, *thinking));
        }
        add(current.and_then(|current| complete(offers, current)));
    } else {
        for helper in chosen {
            add(complete(offers, helper));
        }
    }
    found
}

fn small(offers: &[Offer], part: &str, thinking: Option<&str>) -> Option<Helper> {
    let has = |text: &str| text.to_lowercase().contains(part);
    offers.iter().find_map(|offer| {
        let mut models = offer.models.iter();
        let model = models.find(|model| has(&model.id) || has(&model.label))?;
        Some(helper(&offer.provider, model, thinking))
    })
}

fn helper(provider: &str, model: &Model, thinking: Option<&str>) -> Helper {
    let known = |level: &&str| model.thinking.iter().any(|known| known.id == *level);
    let thinking = thinking.filter(known).map(str::to_owned);
    Helper {
        provider: provider.into(),
        model: Some(model.id.clone()),
        thinking: thinking.or_else(|| model.default_thinking.clone()),
    }
}

/// Adds the usual model if none was named. `None` without a provider.
fn complete(offers: &[Offer], wanted: &Helper) -> Option<Helper> {
    let provider = wanted.provider.trim();
    if provider.is_empty() {
        return None;
    }
    let model = wanted.model.as_deref().map(str::trim);
    let model = model.filter(|model| !model.is_empty());
    let thinking = wanted.thinking.as_deref();
    let as_named = Helper {
        provider: provider.into(),
        model: model.map(str::to_owned),
        thinking: wanted.thinking.clone().filter(|level| !level.is_empty()),
    };
    let offer = offers.iter().find(|offer| offer.provider == provider);
    Some(match (offer, model) {
        (Some(offer), None) => {
            let usual = offer.models.iter().find(|model| model.is_default());
            match usual.or(offer.models.first()) {
                Some(model) => helper(provider, model, thinking),
                None => Helper {
                    provider: provider.into(),
                    ..Helper::default()
                },
            }
        }
        // Some providers pass on the models of others, whom the user may have named instead.
        (None, Some(model)) => passed_on(offers, provider, model, thinking).unwrap_or(as_named),
        _ => as_named,
    })
}

fn passed_on(offers: &[Offer], maker: &str, name: &str, thinking: Option<&str>) -> Option<Helper> {
    let same = |one: &str, other: &str| one.to_lowercase() == other.to_lowercase();
    let whole = format!("{maker}/{name}");
    offers.iter().find_map(|offer| {
        let model = offer.models.iter().find(|model| {
            let says = |field: &str, text: &str| {
                let value = model.metadata.get(field).and_then(|value| value.as_str());
                value.is_some_and(|value| same(value, text))
            };
            says("providerId", maker)
                && (same(&model.id, name) || same(&model.id, &whole) || says("modelId", name))
        })?;
        Some(helper(&offer.provider, model, thinking))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::Thinking;
    use super::*;

    const USUAL: [Hint; 2] = [("haiku", None), ("5.4-mini", Some("low"))];

    fn model(id: &str, levels: &[&str], usual: Option<&str>) -> Model {
        let level = |id: &&str| Thinking {
            id: (*id).into(),
            ..Thinking::default()
        };
        Model {
            id: id.into(),
            label: id.into(),
            thinking: levels.iter().map(level).collect(),
            default_thinking: usual.map(str::to_owned),
            ..Model::default()
        }
    }

    fn offers() -> Vec<Offer> {
        let mut passed_on = model("deep/one", &[], None);
        passed_on
            .metadata
            .insert("providerId".into(), json!("Deep"));
        let mut large = model("gpt-5.4", &["low", "high"], Some("high"));
        large.default = Some(true);
        let small = model("gpt-5.4-mini", &["low", "high"], Some("high"));
        vec![
            Offer {
                provider: "codex".into(),
                models: vec![small, large],
            },
            Offer {
                provider: "claude".into(),
                models: vec![model("claude-Haiku-4-5", &[], None)],
            },
            Offer {
                provider: "opencode".into(),
                models: vec![passed_on],
            },
            Offer {
                provider: "absent".into(),
                models: vec![],
            },
        ]
    }

    fn helper(provider: &str, model: &str, thinking: &str) -> Helper {
        let some = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
        Helper {
            provider: provider.into(),
            model: some(model),
            thinking: some(thinking),
        }
    }

    #[test]
    fn small_models_come_before_the_one_in_use() {
        let found = helpers(&offers(), &[], &USUAL, Some(&helper("codex", "", "")));
        let expected = [
            helper("claude", "claude-Haiku-4-5", ""),
            helper("codex", "gpt-5.4-mini", "low"),
            helper("codex", "gpt-5.4", "high"),
        ];
        assert_eq!(found, expected);
        let same = helper("codex", "gpt-5.4-mini", "low");
        assert_eq!(helpers(&offers(), &[], &USUAL, Some(&same)).len(), 2);
    }

    #[test]
    fn only_the_users_choice_counts_if_there_is_one() {
        let chosen = [
            helper(" ", "x", ""),
            helper("codex", "", "low"),
            helper("codex", "own", "odd"),
            helper("deep", "ONE", ""),
            helper("deep", "two", "low"),
            helper("absent", "", "low"),
            helper("gone", "", "low"),
        ];
        let expected = [
            helper("codex", "gpt-5.4", "low"),
            helper("codex", "own", "odd"),
            helper("opencode", "deep/one", ""),
            helper("deep", "two", "low"),
            helper("absent", "", ""),
            helper("gone", "", "low"),
        ];
        let current = helper("claude", "", "");
        let found = helpers(&offers(), &chosen, &USUAL, Some(&current));
        assert_eq!(found, expected);
    }
}
