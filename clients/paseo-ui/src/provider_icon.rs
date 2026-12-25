//! The icons of AI providers, drawn in one color as Paseo does.
//!
//! They are marks of other companies and projects, and only name the provider that they belong to.
//! `THIRD_PARTY_NOTICES.md` says where each comes from.

/// The icon of a provider that Paseo knows by its ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderIcon(usize);

impl ProviderIcon {
    /// `None` for a provider without an icon of its own. See [`Icon::of_provider`] for what it
    /// shows then.
    ///
    /// [`Icon::of_provider`]: crate::icon::Icon::of_provider
    pub fn named(id: &str) -> Option<Self> {
        let found = ICONS.binary_search_by_key(&id, |(name, _)| name);
        found.ok().map(Self)
    }

    pub(crate) const fn file(self) -> &'static str {
        ICONS[self.0].1
    }
}

macro_rules! icons {
    ($($id:literal),+ $(,)?) => {
        [$(($id, include_str!(concat!("../assets/providers/", $id, ".svg")))),+]
    };
}

/// By ID, in order.
static ICONS: [(&str, &str); 48] = icons![
    "agy",
    "amp-acp",
    "antigravity",
    "auggie",
    "autohand",
    "claude",
    "cline",
    "codebuddy-code",
    "codewhale",
    "codex",
    "copilot",
    "cortex-code",
    "corust-agent",
    "crow-cli",
    "cursor",
    "deepagents",
    "devin",
    "dimcode",
    "dirac",
    "factory-droid",
    "fast-agent",
    "fx",
    "gemini",
    "gjc",
    "glm-acp-agent",
    "goose",
    "grok",
    "hermes",
    "hoplite",
    "junie",
    "kilo",
    "kimi",
    "kiro",
    "minimax",
    "minimax-code",
    "minion-code",
    "mistral-vibe",
    "nova",
    "omp",
    "opencode",
    "pi",
    "poolside",
    "qoder",
    "qwen-code",
    "sigit",
    "stakpak",
    "traecli",
    "vtcode",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icon::Icon;

    #[test]
    fn each_is_found_by_its_id() {
        assert!(ICONS.is_sorted_by_key(|(id, _)| id));
        for (at, (id, _)) in ICONS.iter().enumerate() {
            assert_eq!(ProviderIcon::named(id), Some(ProviderIcon(at)), "{id}");
        }
        for unknown in ["", "Claude", "zzz"] {
            assert_eq!(Icon::of_provider(unknown), Icon::Bot, "{unknown}");
        }
    }
}
