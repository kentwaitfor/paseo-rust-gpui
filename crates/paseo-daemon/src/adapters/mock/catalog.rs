//! The modes and models of the test provider, and how fast each model answers.

use std::time::Duration;

use paseo_core::agents::{Mode, Model, Thinking};
use serde_json::{Map, Value};

pub const DEFAULT_MODEL: &str = "five-minute-stream";
pub const DEFAULT_MODE: &str = "load-test";

/// How a model answers a message that asks for nothing special.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    pub length: Duration,
    pub pause: Duration,
    /// How many pieces come at once. Without it they come one by one.
    pub burst: Option<Burst>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Burst {
    pub least: u32,
    pub most: u32,
}

impl Burst {
    /// The same numbers every time, so that two runs can be compared.
    pub fn size(self, index: u32) -> u32 {
        let mut hash = index.wrapping_add(1).wrapping_mul(2_654_435_761);
        hash ^= hash >> 15;
        hash = hash.wrapping_mul(2_246_822_519);
        hash ^= hash >> 13;
        self.least + hash % (self.most - self.least + 1)
    }
}

/// An unknown model answers like the usual one.
pub fn pace(model: &str) -> Pace {
    let models = models();
    let model = models.iter().find(|known| known.id == model);
    let metadata = model.or(models.first()).map(|model| &model.metadata);
    let number = |name: &str| metadata?.get(name).and_then(Value::as_u64);
    let time = |name, usual| Duration::from_millis(number(name).unwrap_or(usual));
    let size = |name| number(name).and_then(|size| u32::try_from(size).ok());
    let burst = size("burstMinTokens")
        .zip(size("burstMaxTokens"))
        .map(|(least, most)| Burst { least, most });
    Pace {
        length: time("durationMs", 300_000),
        pause: match burst {
            Some(_) => time("burstGapMs", 90),
            None => time("intervalMs", 40),
        },
        burst,
    }
}

pub fn modes() -> Vec<Mode> {
    let mode = |id: &str, label: &str, description: &str, icon: &str, tier: &str| Mode {
        id: id.into(),
        label: label.into(),
        description: Some(description.into()),
        icon: Some(icon.into()),
        color_tier: Some(tier.into()),
        permission_tier: Some(tier.into()),
        unattended: false,
    };
    vec![
        mode(
            DEFAULT_MODE,
            "Load Test",
            "Streams repeated markdown, reasoning, and tool calls for app stress testing",
            "ShieldOff",
            "dangerous",
        ),
        mode(
            "approval-test",
            "Approval Test",
            "Alternate development-only permission mode for preference tests",
            "ShieldCheck",
            "safe",
        ),
    ]
}

/// Paseo's list, with the paces that its texts promise.
pub fn models() -> Vec<Model> {
    let model =
        |id: &str, label: &str, description: Option<&str>, length: u64, interval: u64| Model {
            id: id.into(),
            label: label.into(),
            description: description.map(str::to_owned),
            metadata: Map::from_iter([
                ("durationMs".into(), length.into()),
                ("intervalMs".into(), interval.into()),
            ]),
            ..Model::default()
        };
    let thinks = |model: Model, levels: &[(&str, &str)]| Model {
        thinking: levels
            .iter()
            .enumerate()
            .map(|(at, (id, label))| Thinking {
                id: (*id).into(),
                label: (*label).into(),
                description: None,
                default: (at == 0).then_some(true),
                metadata: Map::new(),
            })
            .collect(),
        default_thinking: levels.first().map(|(id, _)| (*id).into()),
        ..model
    };
    let levels = [("low", "Low"), ("medium", "Medium"), ("high", "High")];
    let mut bursty = model(
        "bursty-stream",
        "Bursty stream",
        Some(
            "Emits tokens in uneven bursts separated by idle gaps, reproducing the lumpy arrival \
             pattern real models produce. Use this to measure streaming smoothness.",
        ),
        60_000,
        0,
    );
    for (name, value) in [
        ("burstMinTokens", 1),
        ("burstMaxTokens", 40),
        ("burstGapMs", 90),
    ] {
        bursty.metadata.insert(name.into(), value.into());
    }
    vec![
        Model {
            aliases: vec!["legacy-five-minute-stream".into()],
            default: Some(true),
            ..thinks(
                model(
                    DEFAULT_MODEL,
                    "Five minute stream",
                    Some(
                        "Realistic agent flow streamed as sub-word tokens for five minutes (good \
                         for scroll/coalesce debugging).",
                    ),
                    300_000,
                    40,
                ),
                &levels,
            )
        },
        model(
            "thirty-minute-stream",
            "Thirty minute stream",
            Some("Long-running realistic stream for extended scroll-anchor debugging."),
            1_800_000,
            50,
        ),
        Model {
            retired: true,
            ..thinks(
                model(
                    "legacy-five-minute-stream",
                    "Legacy five minute stream",
                    None,
                    300_000,
                    40,
                ),
                &levels,
            )
        },
        model(
            "one-minute-stream",
            "One minute stream",
            Some("Shorter realistic stream for quick manual checks."),
            60_000,
            40,
        ),
        bursty,
        thinks(
            model(
                "ten-second-stream",
                "Ten second stream",
                Some("Fast realistic stream for tests and smoke checks."),
                10_000,
                5,
            ),
            &levels,
        ),
        thinks(
            model(
                "max-only-thinking-stream",
                "Max-only thinking stream",
                Some("Fast realistic stream with one supported thinking level."),
                10_000,
                5,
            ),
            &[("max", "Max")],
        ),
        Model {
            retired: true,
            ..model(
                "e2e-fast-stream",
                "E2E fast stream",
                Some("Short deterministic stream for browser tests."),
                2_000,
                20,
            )
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_has_its_own_pace() {
        let short = pace("e2e-fast-stream");
        assert_eq!(short.length, Duration::from_secs(2));
        assert_eq!(short.pause, Duration::from_millis(20));
        assert_eq!(pace("unknown"), pace(DEFAULT_MODEL));
        let bursty = pace("bursty-stream");
        assert_eq!(bursty.pause, Duration::from_millis(90));
        // Calculated with the original.
        let sizes = bursty
            .burst
            .map(|burst| [0, 1, 2, 3, 4].map(|index| burst.size(index)));
        assert_eq!(sizes, Some([19, 29, 6, 1, 19]));
    }
}
