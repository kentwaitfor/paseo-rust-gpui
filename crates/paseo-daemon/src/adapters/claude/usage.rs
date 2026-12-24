//! Tokens, money and times, as Claude Code reports them.

use paseo_core::agents::Usage;
use paseo_core::timeline::Metric;
use serde_json::Value;

/// How full the conversation is.
#[derive(Default)]
pub struct Tokens {
    pub limit: Option<u64>,
    /// The last request to the model: what went in, and what came out so far.
    request: Option<(Prompt, u64)>,
    /// What was left after Claude shortened the conversation.
    after_compaction: Option<u64>,
    had_result: bool,
}

#[derive(Clone, Copy, Default)]
struct Prompt {
    new: u64,
    cache_written: u64,
    cache_read: u64,
}

impl Prompt {
    /// The numbers that are there replace those of `earlier`.
    fn read(usage: &Value, earlier: Self) -> Self {
        let count = |name: &str, earlier| usage[name].as_u64().unwrap_or(earlier);
        Self {
            new: count("input_tokens", earlier.new),
            cache_written: count("cache_creation_input_tokens", earlier.cache_written),
            cache_read: count("cache_read_input_tokens", earlier.cache_read),
        }
    }

    fn total(self) -> u64 {
        self.new + self.cache_written + self.cache_read
    }
}

fn total(usage: &Value) -> Option<u64> {
    let output = usage["output_tokens"].as_u64().unwrap_or_default();
    Some(Prompt::read(usage, Prompt::default()).total() + output).filter(|total| *total > 0)
}

impl Tokens {
    pub fn new(limit: Option<u64>) -> Self {
        Self {
            limit,
            ..Self::default()
        }
    }

    pub fn begin_turn(&mut self) {
        self.request = None;
        self.after_compaction = None;
    }

    fn used(&self) -> Option<u64> {
        let (prompt, output) = self.request?;
        Some(prompt.total() + output).filter(|used| *used > 0)
    }

    /// Takes a piece of a message. Returns the new numbers if it has any.
    pub fn piece(&mut self, event: &Value) -> Option<Usage> {
        match event["type"].as_str()? {
            "message_start" => {
                let usage = &event["message"]["usage"];
                usage["input_tokens"].as_u64()?;
                self.request = Some((Prompt::read(usage, Prompt::default()), 0));
            }
            "message_delta" => {
                let output = event["usage"]["output_tokens"].as_u64()?;
                let (prompt, _) = self.request?;
                self.request = Some((Prompt::read(&event["usage"], prompt), output));
            }
            _ => return None,
        }
        Some(Usage {
            context_window_used_tokens: Some(self.used()?),
            context_window_max_tokens: self.limit,
            ..Usage::default()
        })
    }

    pub fn compacted(&mut self, left: Option<u64>) -> Usage {
        self.request = None;
        self.after_compaction = left;
        Usage {
            context_window_used_tokens: left,
            context_window_max_tokens: self.limit,
            ..Usage::default()
        }
    }

    /// The numbers of a whole turn.
    pub fn result(&mut self, result: &Value, model: Option<&str>) -> Option<Usage> {
        let first = !std::mem::replace(&mut self.had_result, true);
        let after_compaction = self.after_compaction.take();
        let usage = &result["usage"];
        if !usage.is_object() {
            return None;
        }
        let of_model = model.map(|model| &result["modelUsage"][model]["contextWindow"]);
        let limit = of_model.and_then(Value::as_u64).filter(|limit| *limit > 0);
        self.limit = limit.or(self.limit);
        let steps = usage["iterations"].as_array();
        let last_step = steps.and_then(|steps| steps.iter().rfind(|step| step.is_object()));
        let used = self
            .used()
            .or_else(|| last_step.and_then(total))
            .or_else(|| first.then(|| total(usage)).flatten())
            .or(after_compaction);
        Some(Usage {
            input_tokens: usage["input_tokens"].as_u64(),
            cached_input_tokens: usage["cache_read_input_tokens"].as_u64(),
            output_tokens: usage["output_tokens"].as_u64(),
            total_cost_usd: result["total_cost_usd"].as_f64(),
            context_window_max_tokens: self.limit,
            context_window_used_tokens: used,
        })
    }
}

/// Facts about a turn for people to read.
#[derive(Default)]
pub struct Meter {
    /// Claude counts the money since it started, so a turn's cost is the difference.
    cost: Option<f64>,
}

impl Meter {
    /// Returns the facts of the turn, and those of the whole conversation if they are known.
    pub fn result(&mut self, result: &Value, model: Option<&str>) -> (Vec<Metric>, Vec<Metric>) {
        let amount = |value: &Value| value.as_f64().filter(|amount| *amount >= 0.0);
        let cost = amount(&result["total_cost_usd"]);
        let earlier = self.cost;
        // Claude reports nothing after a crash.
        self.cost = cost.filter(|cost| *cost > 0.0).or(earlier);
        let spent = cost.zip(earlier).map(|(cost, earlier)| cost - earlier);

        let usage = &result["usage"];
        let output = usage["output_tokens"].as_u64();
        let known = output.filter(|_| usage["input_tokens"].is_u64());
        let tokens = known.map(|output| (Prompt::read(usage, Prompt::default()), output));
        let time = |label: &str, name: &str| {
            amount(&result[name]).map(|time| Metric::new(label, duration(time)))
        };
        let steps = result["num_turns"].as_u64().filter(|steps| *steps > 1);
        let money = |spent: Option<f64>| Some(Metric::new("Cost", dollars(spent?)?));
        let turn = [
            model.map(|model| Metric::new("Model", model)),
            time("Elapsed", "duration_ms"),
            time("Model time", "duration_api_ms"),
            time("TTFT", "ttft_ms"),
            steps.map(|steps| Metric::new("Steps", steps.to_string())),
            tokens.and_then(|(prompt, output)| both_ways(prompt.new, output)),
            tokens.and_then(|(prompt, _)| cache("Cache", prompt)),
            money(spent),
        ];
        let mut whole = vec![];
        if result["subtype"] == "success" {
            let models = result["modelUsage"].as_object();
            let sum = models
                .into_iter()
                .flatten()
                .try_fold((0, 0), |sum, (_, usage)| {
                    let input = usage["inputTokens"].as_u64()?;
                    Some((sum.0 + input, sum.1 + usage["outputTokens"].as_u64()?))
                });
            let parts = [
                sum.and_then(|(input, output)| both_ways(input, output)),
                tokens.and_then(|(prompt, _)| cache("Cache (last turn)", prompt)),
                money(cost),
            ];
            whole.extend(parts.into_iter().flatten());
        }
        (turn.into_iter().flatten().collect(), whole)
    }
}

fn both_ways(input: u64, output: u64) -> Option<Metric> {
    let value = format!("{} ↑ · {} ↓", count(input), count(output));
    (input + output > 0).then(|| Metric::new("Tokens", value))
}

/// How much of the prompt Claude had read before.
fn cache(label: &str, prompt: Prompt) -> Option<Metric> {
    let total = prompt.total();
    // Rounded to whole percent.
    let percent = (prompt.cache_read * 200 + total).checked_div(total * 2)?;
    let mut metric = Metric::new(label, format!("{percent}%"));
    metric.tone = (percent >= 50).then(|| "ok".into());
    Some(metric)
}

fn duration(milliseconds: f64) -> String {
    if milliseconds > 0.0 && milliseconds < 50.0 {
        return "<0.1s".into();
    }
    let tenths = (milliseconds / 100.0).round();
    if tenths < 600.0 {
        return format!("{:.1}s", tenths / 10.0);
    }
    let seconds = (milliseconds / 1000.0).round();
    format!("{}m {}s", (seconds / 60.0).floor(), seconds % 60.0)
}

fn count(tokens: u64) -> String {
    let hundreds = (tokens + 50) / 100;
    if tokens < 1000 {
        tokens.to_string()
    } else if hundreds < 10_000 {
        format!("{}.{}K", hundreds / 10, hundreds % 10)
    } else {
        let tenths = (tokens + 50_000) / 100_000;
        format!("{}.{}M", tenths / 10, tenths % 10)
    }
}

fn dollars(amount: f64) -> Option<String> {
    if amount <= 0.0 {
        None
    } else if amount < 0.0005 {
        Some("<$0.001".into())
    } else if amount < 0.9995 {
        Some(format!("${amount:.3}"))
    } else {
        Some(format!("${amount:.2}"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_conversation_fills_up_while_claude_writes() {
        let mut tokens = Tokens::new(Some(1000));
        let start = json!({ "type": "message_start", "message": { "usage": {
            "input_tokens": 100, "cache_read_input_tokens": 40, "output_tokens": 1 } } });
        let used = |usage: Option<Usage>| usage.unwrap().context_window_used_tokens;
        assert_eq!(used(tokens.piece(&start)), Some(140));
        let delta = json!({ "type": "message_delta", "usage": { "output_tokens": 7 } });
        assert_eq!(used(tokens.piece(&delta)), Some(147));
        let result = json!({ "usage": { "input_tokens": 300, "output_tokens": 9 },
                             "modelUsage": { "m": { "contextWindow": 2000 } } });
        let whole = tokens.result(&result, Some("m")).unwrap();
        assert_eq!(whole.context_window_used_tokens, Some(147));
        assert_eq!(whole.context_window_max_tokens, Some(2000));
        // Later turns add up, so their sum does not say how full it is.
        tokens.begin_turn();
        let whole = tokens.result(&result, None).unwrap();
        assert_eq!(whole.context_window_used_tokens, None);
        tokens.compacted(Some(50));
        assert_eq!(used(tokens.result(&result, None)), Some(50));
    }

    #[test]
    fn a_turns_cost_is_what_was_added() {
        let mut meter = Meter::default();
        let result = |cost: f64| {
            json!({
                "subtype": "success", "total_cost_usd": cost, "duration_ms": 61_400, "num_turns": 1,
                "usage": { "input_tokens": 1200, "cache_read_input_tokens": 1300, "output_tokens": 34 },
            })
        };
        let shown = |metrics: Vec<Metric>| {
            let line = |metric: Metric| format!("{}={}", metric.label, metric.value);
            metrics.into_iter().map(line).collect::<Vec<_>>().join(", ")
        };
        let (turn, whole) = meter.result(&result(0.5), Some("m"));
        assert_eq!(turn[3].tone.as_deref(), Some("ok"));
        assert_eq!(
            shown(turn),
            "Model=m, Elapsed=1m 1s, Tokens=1.2K ↑ · 34 ↓, Cache=52%"
        );
        assert_eq!(shown(whole), "Cache (last turn)=52%, Cost=$0.500");
        let (turn, _) = meter.result(&result(1.75), None);
        assert!(shown(turn).ends_with("Cost=$1.25"));
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(
            [count(999), count(1000), count(999_950)],
            ["999", "1.0K", "1.0M"]
        );
        assert_eq!(
            [duration(0.0), duration(9.0), duration(59_960.0)],
            ["0.0s", "<0.1s", "1m 0s"]
        );
        assert_eq!(dollars(0.0001).as_deref(), Some("<$0.001"));
        assert_eq!(dollars(0.0), None);
    }
}
