//! Facts about a turn and a conversation for people to read, from what OpenCode wrote down.

use paseo_core::timeline::Metric;

use super::wire::{
    Assistant, Kind, Message, MessageTime, ModelRef, Part, Progress, Session, Tokens,
};

/// A faster model than this has a wrong clock.
const FASTEST: f64 = 5000.0;

/// One answer of the model in a turn.
#[derive(Clone, Copy)]
struct Step<'a> {
    time: MessageTime,
    answer: &'a Assistant,
}

/// One message of the user and the steps that answered it.
#[derive(Default)]
struct Turn<'a> {
    began: u64,
    steps: Vec<Step<'a>>,
}

/// The facts of the turn that just ended. Empty if it did not end well enough to tell.
pub fn of_last_turn(messages: &[Message]) -> Vec<Metric> {
    last_turn(messages).map_or_else(Vec::new, |turn| turn.metrics())
}

/// A turn ends with its mark, so a message that joined a running turn is a part of it. OpenCode's
/// older conversations have no such marks, and there each message begins a turn.
fn last_turn(messages: &[Message]) -> Option<Turn<'_>> {
    let marked = |message: &Message| matches!(message.kind, Kind::Idle { .. });
    let marks = messages.iter().any(marked);
    let mut last: Option<Turn<'_>> = None;
    let mut open = false;
    for message in messages {
        match &message.kind {
            Kind::User { .. } | Kind::Synthetic if !marks || !open => {
                last = Some(Turn {
                    began: message.time.created,
                    steps: vec![],
                });
                open = true;
            }
            Kind::Assistant(answer) if open => {
                let time = message.time;
                last.as_mut()?.steps.push(Step { time, answer });
            }
            Kind::Idle { .. } => open = false,
            _ => {}
        }
    }
    last
}

/// The facts of the whole conversation. OpenCode counts these itself, because it may have
/// forgotten the first messages. Only the last answer's share of known tokens says something.
pub fn of_session(session: &Session, last_answer: Option<Tokens>) -> Vec<Metric> {
    let parts = [
        both_ways(session.tokens),
        last_answer.and_then(|tokens| cache("Cache (last reply)", tokens)),
        cost(Some(session.cost)),
    ];
    parts.into_iter().flatten().collect()
}

pub fn last_answer(messages: &[Message]) -> Option<Tokens> {
    messages.iter().rev().find_map(|message| {
        let Kind::Assistant(answer) = &message.kind else {
            return None;
        };
        message.time.completed.and(answer.tokens)
    })
}

impl Turn<'_> {
    fn metrics(&self) -> Vec<Metric> {
        let steps = &self.steps;
        let Some(last) = steps.last() else {
            return vec![];
        };
        if steps.iter().any(|step| step.time.completed.is_none()) {
            return vec![];
        }
        let sum = |of: &dyn Fn(&Step<'_>) -> Option<u64>| {
            steps
                .iter()
                .try_fold(0_u64, |sum, step| sum.checked_add(of(step)?))
        };
        let model_time = sum(&|step| step.model_time());
        let tool_time = sum(&|step| step.tool_time());
        let first_token = sum(&|step| step.first_token());
        let tokens = self.tokens();
        let money = steps.iter().try_fold(0.0, |sum, step| {
            let cost = step.answer.cost.filter(|cost| *cost >= 0.0);
            cost.map(|cost| sum + cost)
        });
        let elapsed = last.time.completed;
        let elapsed = elapsed.and_then(|end| end.checked_sub(self.began));
        let model = last.answer.model.as_ref();
        let count = steps.len();
        let parts = [
            model.map(|model| Metric::new("Model", full_name(model))),
            last.speed().map(|speed| Metric::new("Response", speed)),
            tokens
                .zip(model_time)
                .and_then(|(tokens, time)| speed(generated(tokens), time))
                .map(|speed| Metric::new("Whole turn", speed)),
            time("Elapsed", elapsed),
            time("Model time", model_time),
            tool_time
                .filter(|_| steps.iter().any(|step| step.has_tools()))
                .and_then(|sum| time("Tool time", Some(sum))),
            first_token.map(|sum| {
                let label = if count == 1 { "TTFT" } else { "Average TTFT" };
                Metric::new(label, duration(sum as f64 / count as f64))
            }),
            (count > 1).then(|| Metric::new("Steps", count.to_string())),
            tokens.and_then(both_ways),
            tokens.and_then(|tokens| cache("Cache", tokens)),
            cost(money),
        ];
        parts.into_iter().flatten().collect()
    }

    /// `None` if one step does not say, so that nobody sees half of a sum.
    fn tokens(&self) -> Option<Tokens> {
        let mut sum = Tokens::default();
        for step in &self.steps {
            let tokens = step.answer.tokens?;
            sum.input += tokens.input;
            sum.output += tokens.output;
            sum.reasoning += tokens.reasoning;
            sum.cache.read += tokens.cache.read;
            sum.cache.write += tokens.cache.write;
        }
        Some(sum)
    }
}

impl Step<'_> {
    fn has_tools(&self) -> bool {
        let mut parts = self.answer.content.iter();
        parts.any(|part| matches!(part, Part::Tool(_)))
    }

    /// How long tools ran. Those that ran side by side count once. `None` if a time makes no
    /// sense.
    fn tool_time(&self) -> Option<u64> {
        let (created, completed) = (self.time.created, self.time.completed?);
        if completed < created {
            return None;
        }
        let mut runs = vec![];
        for part in &self.answer.content {
            let Part::Tool(tool) = part else { continue };
            let ran = match (tool.time.ran, tool.state.status == Progress::Error) {
                // It failed before it could run.
                (None, true) => continue,
                (ran, _) => ran?,
            };
            let ended = tool.time.completed?;
            if !tool.state.status.is_over() || ran < created || ended < ran || completed < ended {
                return None;
            }
            runs.push((ran, ended));
        }
        runs.sort_unstable();
        let mut sum = 0;
        let mut until = 0;
        for (start, end) in runs {
            sum += end.saturating_sub(start.max(until));
            until = until.max(end);
        }
        Some(sum)
    }

    fn model_time(&self) -> Option<u64> {
        let whole = self.time.completed?.checked_sub(self.time.created)?;
        whole.checked_sub(self.tool_time()?)
    }

    fn first_token(&self) -> Option<u64> {
        let first = self.time.first_token?;
        let known = first > self.time.created && first <= self.time.completed?;
        known.then(|| first - self.time.created)
    }

    /// How fast the answer came once it began. A step with tools does not say.
    fn speed(&self) -> Option<String> {
        if self.answer.error.is_some() || self.has_tools() {
            return None;
        }
        let first = self.time.first_token?;
        let end = self.time.streamed?;
        if first < self.time.created || end > self.time.completed? {
            return None;
        }
        speed(generated(self.answer.tokens?), end.checked_sub(first)?)
    }
}

fn generated(tokens: Tokens) -> u64 {
    tokens.output.saturating_add(tokens.reasoning)
}

fn full_name(model: &ModelRef) -> String {
    let variant = model.variant.as_ref();
    match variant.filter(|variant| !variant.is_empty()) {
        Some(variant) => format!("{} ({variant})", model.name()),
        None => model.name(),
    }
}

fn speed(tokens: u64, milliseconds: u64) -> Option<String> {
    let speed = tokens as f64 / (milliseconds as f64 / 1000.0);
    let known = milliseconds > 0 && speed <= FASTEST && speed.round() > 0.0;
    known.then(|| format!("~{} tok/s", speed.round()))
}

fn both_ways(tokens: Tokens) -> Option<Metric> {
    let (input, output) = (tokens.input, generated(tokens));
    let value = format!("{} ↑ · {} ↓", count(input), count(output));
    (input > 0 || output > 0).then(|| Metric::new("Tokens", value))
}

/// How much of what the model read was known to it already.
fn cache(label: &str, tokens: Tokens) -> Option<Metric> {
    let read = tokens.cache.read as f64;
    let total = tokens.input as f64 + read + tokens.cache.write as f64;
    if total <= 0.0 {
        return None;
    }
    let percent = (read / total * 100.0).round();
    let mut metric = Metric::new(label, format!("{percent}%"));
    metric.tone = (percent >= 50.0).then(|| "ok".into());
    Some(metric)
}

fn cost(amount: Option<f64>) -> Option<Metric> {
    let amount = amount.filter(|amount| *amount > 0.0)?;
    let value = if amount < 0.0005 {
        "<$0.001".into()
    } else if amount < 0.9995 {
        format!("${amount:.3}")
    } else {
        format!("${amount:.2}")
    };
    Some(Metric::new("Cost", value))
}

fn time(label: &str, milliseconds: Option<u64>) -> Option<Metric> {
    Some(Metric::new(label, duration(milliseconds? as f64)))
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
    let hundreds = tokens.saturating_add(50) / 100;
    if tokens < 1000 {
        tokens.to_string()
    } else if hundreds < 10_000 {
        format!("{}.{}K", hundreds / 10, hundreds % 10)
    } else {
        let tenths = tokens.saturating_add(50_000) / 100_000;
        format!("{}.{}M", tenths / 10, tenths % 10)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn messages(all: Value) -> Vec<Message> {
        serde_json::from_value(all).unwrap()
    }

    fn texts(metrics: &[Metric]) -> Vec<String> {
        let line = |metric: &Metric| format!("{}: {}", metric.label, metric.value);
        metrics.iter().map(line).collect()
    }

    fn answer(id: &str, time: Value, content: Value) -> Value {
        json!({
            "id": id, "type": "assistant", "time": time, "content": content,
            "model": { "id": "m", "providerID": "p", "variant": "high" }, "cost": 0.25,
            "tokens": { "input": 100, "output": 150, "reasoning": 50,
                        "cache": { "read": 300, "write": 0 } },
        })
    }

    #[test]
    fn a_turn_adds_up_its_steps() {
        let tool = |ran: u64, completed: u64| {
            json!({ "type": "tool", "id": "c", "name": "read", "state": { "status": "completed" },
                    "time": { "created": 1, "ran": ran, "completed": completed } })
        };
        let first = json!({ "created": 1000, "firstToken": 1200, "completed": 4000 });
        let second =
            json!({ "created": 4000, "firstToken": 4400, "streamed": 5400, "completed": 5500 });
        let all = messages(json!([
            { "id": "a", "type": "user", "text": "Hi", "time": { "created": 900 } },
            answer("b", first, json!([tool(2000, 3000), tool(2500, 3500)])),
            { "id": "c", "type": "user", "text": "more", "time": { "created": 3000 } },
            answer("d", second, json!([{ "type": "text", "text": "Hi" }])),
            { "id": "e", "type": "idle", "outcome": "succeeded", "time": { "created": 5500 } },
        ]));
        let expected = [
            "Model: p/m (high)",
            "Response: ~200 tok/s",
            "Whole turn: ~133 tok/s",
            "Elapsed: 4.6s",
            "Model time: 3.0s",
            "Tool time: 1.5s",
            "Average TTFT: 0.3s",
            "Steps: 2",
            "Tokens: 200 ↑ · 400 ↓",
            "Cache: 75%",
            "Cost: $0.500",
        ];
        let metrics = of_last_turn(&all);
        assert_eq!(texts(&metrics), expected);
        assert_eq!(metrics[9].tone.as_deref(), Some("ok"));
        assert_eq!(last_answer(&all).unwrap().cache.read, 300);
    }

    #[test]
    fn an_unfinished_step_says_nothing() {
        let all = messages(json!([
            { "id": "a", "type": "user", "text": "Hi", "time": { "created": 900 } },
            answer("b", json!({ "created": 1000 }), json!([])),
        ]));
        assert_eq!(of_last_turn(&all), []);
        assert!(last_answer(&all).is_none());
        assert_eq!(of_last_turn(&[]), []);
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(count(999), "999");
        assert_eq!(count(12_345), "12.3K");
        assert_eq!(count(1_250_000), "1.3M");
        assert_eq!(duration(20.0), "<0.1s");
        assert_eq!(duration(75_000.0), "1m 15s");
        assert_eq!(speed(100_000, 1000), None);
    }
}
