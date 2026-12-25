//! How much an agent still remembers.

use paseo_protocol::{AgentSnapshotPayloadLastUsage, Number};

/// The tokens that an agent holds, and how many it can hold.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Context {
    held: Option<(f64, f64)>,
    cost: Option<f64>,
}

impl Context {
    pub fn of(usage: Option<&AgentSnapshotPayloadLastUsage>) -> Self {
        let number = |number: &Option<Number>| Some(number.as_ref()?.0);
        let Some(usage) = usage else {
            return Self::default();
        };
        let most = number(&usage.context_window_max_tokens).filter(|most| *most > 0.);
        let held = number(&usage.context_window_used_tokens).filter(|held| *held >= 0.);
        Self {
            held: held.zip(most),
            cost: number(&usage.total_cost_usd).filter(|cost| *cost > 0.),
        }
    }

    /// From 0 to 100, and beyond if the agent says so. `None` if it is not known.
    pub fn percentage(self) -> Option<f64> {
        self.held.map(|(held, most)| held / most * 100.)
    }

    /// Such as "12k / 200k tokens".
    pub fn tokens(self) -> Option<String> {
        let (held, most) = self.held?;
        Some(format!("{} / {} tokens", count(held), count(most)))
    }

    /// Such as "$0.25".
    pub fn cost(self) -> Option<String> {
        let digits = |cost| if cost < 0.01 { 4 } else { 2 };
        self.cost.map(|cost| format!("${cost:.*}", digits(cost)))
    }
}

fn count(tokens: f64) -> String {
    let (tokens, unit) = match tokens {
        1_000_000.0.. => (tokens / 1_000_000., "m"),
        1_000.0.. => (tokens / 1_000., "k"),
        _ => (tokens, ""),
    };
    format!("{}{unit}", tokens.round())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn it_says_how_full_the_context_is() {
        let usage = json!({
            "contextWindowUsedTokens": 12_400, "contextWindowMaxTokens": 200_000,
            "totalCostUsd": 0.254,
        });
        let context = Context::of(Some(&serde_json::from_value(usage).unwrap()));
        assert_eq!(context.percentage(), Some(6.2));
        assert_eq!(context.tokens().unwrap(), "12k / 200k tokens");
        assert_eq!(context.cost().unwrap(), "$0.25");
        assert_eq!(count(1_500_000.), "2m");
        assert_eq!(count(999.), "999");
    }

    #[test]
    fn it_does_not_guess() {
        assert_eq!(Context::of(None), Context::default());
        let usage = json!({ "contextWindowUsedTokens": 5, "contextWindowMaxTokens": 0 });
        let context = Context::of(Some(&serde_json::from_value(usage).unwrap()));
        assert_eq!(context, Context::default());
    }
}
