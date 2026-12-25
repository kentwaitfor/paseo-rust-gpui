//! What an agent may do to others and to itself with the tools that the daemon gives it.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::Mode;
use super::family::parent_in;

/// Labels that begin like this belong to Paseo.
const RESERVED: &str = "paseo.";

/// What is in the way, in the words that the agent reads.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("Agent callers cannot write reserved Paseo labels: {}", .0.join(", "))]
    Labels(Vec<String>),
    #[error("Agent {caller} cannot {action} itself")]
    Itself { caller: String, action: String },
    #[error(
        "Agent {caller} is not allowed to {action} agent {target}: target must be a descendant agent"
    )]
    NotBelow {
        caller: String,
        action: String,
        target: String,
    },
    #[error("Agent caller in {0}")]
    Mode(String),
}

/// Agents cannot set the labels that say who works for whom.
pub fn check_labels(labels: &Map<String, Value>) -> Result<(), Refusal> {
    let reserved = |name: &&String| name.trim().to_lowercase().starts_with(RESERVED);
    let reserved: Vec<_> = labels.keys().filter(reserved).cloned().collect();
    if reserved.is_empty() {
        Ok(())
    } else {
        Err(Refusal::Labels(reserved))
    }
}

/// Whether `target` works for `caller`, also through others. `labels` finds the labels of an
/// agent.
pub fn is_below(
    caller: &str,
    target: &str,
    labels: impl Fn(&str) -> Option<Map<String, Value>>,
) -> bool {
    if caller == target {
        return false;
    }
    let mut seen = BTreeSet::new();
    let mut current = target.to_owned();
    while seen.insert(current.clone()) {
        let Some(labels) = labels(&current) else {
            return false;
        };
        match parent_in(&labels) {
            Some(parent) if parent == caller => return true,
            Some(parent) => current = parent.to_owned(),
            None => return false,
        }
    }
    false
}

/// Only an agent that works for the caller, also through others, passes.
pub fn check_below(
    caller: &str,
    target: &str,
    action: &str,
    labels: impl Fn(&str) -> Option<Map<String, Value>>,
) -> Result<(), Refusal> {
    let (caller_id, action) = (caller.to_owned(), action.to_owned());
    if caller == target {
        return Err(Refusal::Itself {
            caller: caller_id,
            action,
        });
    }
    if is_below(caller, target, labels) {
        return Ok(());
    }
    Err(Refusal::NotBelow {
        caller: caller_id,
        action,
        target: target.to_owned(),
    })
}

/// The modes of an open conversation, with what only its provider's catalog says about them.
pub fn with_facts(modes: &[Mode], catalog: &[Mode]) -> Vec<Mode> {
    let known = |id: &str, among: &[Mode]| among.iter().find(|mode| mode.id == id).cloned();
    let more = |mode: &Mode| match known(&mode.id, catalog) {
        None => mode.clone(),
        Some(facts) => Mode {
            icon: mode.icon.clone().or(facts.icon),
            color_tier: mode.color_tier.clone().or(facts.color_tier),
            permission_tier: mode.permission_tier.clone().or(facts.permission_tier),
            unattended: mode.unattended.or(facts.unattended),
            ..mode.clone()
        },
    };
    let others = catalog
        .iter()
        .filter(|mode| known(&mode.id, modes).is_none());
    modes.iter().map(more).chain(others.cloned()).collect()
}

/// The mode that an agent is in or wants, among those of its provider.
#[derive(Debug, Clone, Copy)]
pub struct InMode<'a> {
    pub provider: &'a str,
    /// `None` if the agent never chose one.
    pub mode: Option<&'a str>,
    pub modes: &'a [Mode],
    /// It has options with which the provider asks nobody, whatever the mode is.
    pub asks_nobody: bool,
}

impl<'a> InMode<'a> {
    fn find(&self, id: &str) -> Option<&'a Mode> {
        self.modes.iter().find(|mode| mode.id == id)
    }

    pub(super) fn is_unattended(&self) -> bool {
        let mode = self.mode.and_then(|mode| self.find(mode));
        self.asks_nobody || mode.is_some_and(|mode| mode.is_unattended())
    }

    /// How much a mode allows. `None` if the provider does not say.
    fn rank(&self, mode: &str) -> Option<usize> {
        const TIERS: [&str; 4] = ["planning", "safe", "moderate", "dangerous"];
        let mode = self.find(mode)?;
        let rank = |tier: &Option<String>| {
            let tier = tier.as_deref()?;
            TIERS.iter().position(|known| *known == tier)
        };
        rank(&mode.permission_tier).or_else(|| rank(&mode.color_tier))
    }
}

/// What an agent wants to change about itself.
#[derive(Debug, Clone, Copy)]
pub struct OwnChange<'a> {
    pub mode: Option<&'a str>,
    /// See [`InMode::asks_nobody`]. With the options that it will have then.
    pub asks_nobody: bool,
}

/// An agent cannot allow itself more than the mode that it is in. `usual` is the mode that its
/// provider begins with.
pub fn check_own_change(
    now: InMode,
    change: OwnChange,
    usual: Option<&str>,
) -> Result<(), Refusal> {
    if now.is_unattended() {
        return Ok(());
    }
    // An unset mode never counts as one in which nobody is asked.
    let usual = usual
        .filter(|usual| now.find(usual).is_some_and(|mode| !mode.is_unattended()))
        .filter(|_| now.mode.is_none());
    let current = now.mode.or(usual);
    let provider = now.provider;
    let label = format!("mode '{}' ({provider})", current.unwrap_or("<default>"));
    let next = InMode {
        mode: change.mode.or(now.mode),
        asks_nobody: change.asks_nobody,
        ..now
    };
    let Some(wanted) = change.mode else {
        return match next.is_unattended() {
            true => Err(Refusal::Mode(format!(
                "{label} cannot enable unattended options on itself"
            ))),
            false => Ok(()),
        };
    };
    if next.is_unattended() {
        return Err(Refusal::Mode(format!(
            "{label} cannot set unattended mode or options for '{provider}'"
        )));
    }
    if now.mode == Some(wanted) {
        return Ok(());
    }
    match (current.and_then(|mode| now.rank(mode)), now.rank(wanted)) {
        (Some(current), Some(wanted)) if wanted <= current => Ok(()),
        (Some(_), Some(_)) => Err(Refusal::Mode(format!(
            "{label} cannot set more permissive mode '{wanted}' ({provider})"
        ))),
        _ => Err(Refusal::Mode(format!(
            "constrained {label} cannot switch to unclassified mode '{wanted}' ({provider})"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn labels(agent: &str) -> Option<Map<String, Value>> {
        let parent = match agent {
            "child" => "caller",
            "grandchild" => "child",
            "x" => "y",
            "y" => "x",
            "lost" => "gone",
            "caller" => return Some(Map::new()),
            _ => return None,
        };
        json!({ "paseo.parent-agent-id": parent })
            .as_object()
            .cloned()
    }

    #[test]
    fn only_agents_below_the_caller_can_be_answered() {
        let below = ["child", "grandchild", "x", "lost", "gone", "caller"];
        let below = below.map(|target| is_below("caller", target, labels));
        assert_eq!(below, [true, true, false, false, false, false]);
        assert!(!is_below("child", "caller", labels));

        let check = |target| {
            let checked = check_below("caller", target, "respond to permissions for", labels);
            checked.map_err(|refusal| refusal.to_string())
        };
        assert_eq!(check("grandchild"), Ok(()));
        assert_eq!(
            check("caller").unwrap_err(),
            "Agent caller cannot respond to permissions for itself"
        );
        assert_eq!(
            check("x").unwrap_err(),
            "Agent caller is not allowed to respond to permissions for agent x: target must be a \
             descendant agent"
        );
    }

    #[test]
    fn paseos_own_labels_are_not_for_agents() {
        let check = |labels: Value| {
            let checked = check_labels(labels.as_object().unwrap());
            checked.map_err(|refusal| refusal.to_string())
        };
        assert_eq!(check(json!({ "team": "a", "paseo": "b" })), Ok(()));
        assert_eq!(
            check(json!({ "a": "", " Paseo.x": "", "paseo.parent-agent-id": "b" })).unwrap_err(),
            "Agent callers cannot write reserved Paseo labels:  Paseo.x, paseo.parent-agent-id"
        );
    }

    #[test]
    fn the_catalog_knows_more_about_a_mode() {
        let mode = |id: &str, tier: Option<&str>, unattended: bool| Mode {
            id: id.into(),
            label: id.into(),
            description: None,
            icon: None,
            color_tier: None,
            permission_tier: tier.map(str::to_owned),
            unattended: unattended.then_some(true),
        };
        let open = [mode("all", None, false), mode("own", Some("safe"), false)];
        let catalog = [
            mode("own", Some("moderate"), false),
            mode("new", None, false),
            mode("all", Some("dangerous"), true),
        ];
        let wanted = [
            mode("all", Some("dangerous"), true),
            mode("own", Some("safe"), false),
            mode("new", None, false),
        ];
        assert_eq!(with_facts(&open, &catalog), wanted);

        let says = |unattended| Mode {
            unattended,
            ..mode("m", None, false)
        };
        let both = |own, facts| with_facts(&[says(own)], &[says(facts)])[0].unattended;
        assert_eq!(both(Some(false), Some(true)), Some(false));
        assert_eq!(both(None, Some(false)), Some(false));
        assert_eq!(both(None, None), None);
    }

    #[test]
    fn an_agent_cannot_allow_itself_more() {
        let mode = |id: &str, tier: Option<&str>, color: Option<&str>, unattended: bool| Mode {
            id: id.into(),
            label: id.into(),
            description: None,
            icon: None,
            color_tier: color.map(str::to_owned),
            permission_tier: tier.map(str::to_owned),
            unattended: unattended.then_some(true),
        };
        let modes = [
            mode("plan", Some("planning"), Some("dangerous"), false),
            mode("ask", None, Some("safe"), false),
            mode("edit", Some("moderate"), None, false),
            mode("odd", None, Some("pink"), false),
            mode("all", Some("dangerous"), None, true),
        ];
        let check = |mode: Option<&str>, wanted: &str, usual: Option<&str>| {
            let now = InMode {
                provider: "p",
                mode,
                modes: &modes,
                asks_nobody: false,
            };
            let change = OwnChange {
                mode: Some(wanted),
                asks_nobody: false,
            };
            let checked = check_own_change(now, change, usual);
            checked.map_err(|refusal| refusal.to_string())
        };
        let check_options = |mode: &str, before: bool, wanted: Option<&str>| {
            let now = InMode {
                provider: "p",
                mode: Some(mode),
                modes: &modes,
                asks_nobody: before,
            };
            let change = OwnChange {
                mode: wanted,
                asks_nobody: true,
            };
            check_own_change(now, change, None).map_err(|refusal| refusal.to_string())
        };
        assert_eq!(check_options("ask", true, Some("all")), Ok(()));
        assert_eq!(check_options("all", false, None), Ok(()));
        assert_eq!(
            check_options("ask", false, None).unwrap_err(),
            "Agent caller in mode 'ask' (p) cannot enable unattended options on itself"
        );
        assert_eq!(
            check_options("ask", false, Some("plan")).unwrap_err(),
            "Agent caller in mode 'ask' (p) cannot set unattended mode or options for 'p'"
        );
        for (mode, wanted, usual) in [
            (Some("all"), "all", None),
            (Some("all"), "odd", None),
            (Some("edit"), "ask", None),
            (Some("ask"), "ask", None),
            (Some("odd"), "odd", None),
            (None, "plan", Some("ask")),
        ] {
            assert_eq!(check(mode, wanted, usual), Ok(()), "{mode:?} {wanted}");
        }
        for (mode, wanted, usual, refusal) in [
            (
                Some("ask"),
                "edit",
                None,
                "Agent caller in mode 'ask' (p) cannot set more permissive mode 'edit' (p)",
            ),
            (
                Some("edit"),
                "all",
                None,
                "Agent caller in mode 'edit' (p) cannot set unattended mode or options for 'p'",
            ),
            (
                None,
                "edit",
                Some("ask"),
                "Agent caller in mode 'ask' (p) cannot set more permissive mode 'edit' (p)",
            ),
            (
                None,
                "plan",
                Some("all"),
                "Agent caller in constrained mode '<default>' (p) cannot switch to unclassified \
                 mode 'plan' (p)",
            ),
            (
                Some("ask"),
                "new",
                None,
                "Agent caller in constrained mode 'ask' (p) cannot switch to unclassified mode \
                 'new' (p)",
            ),
        ] {
            assert_eq!(check(mode, wanted, usual).unwrap_err(), refusal);
        }
    }
}
