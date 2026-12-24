//! Finds out what a message asks the test provider to do.

use std::time::Duration;

use paseo_core::agents::Request;
use serde_json::json;

use super::requests::request_for;

/// What happens in a turn.
#[derive(Debug, Clone, PartialEq)]
pub enum Script {
    Fail,
    /// Thoughts in two paragraphs, with time between them.
    Think,
    /// A command that runs for a while.
    Hold(Duration),
    /// A command that goes on for a while after the turn.
    Background(Duration),
    /// A command that runs while the user adds something.
    Replay {
        speaks_first: bool,
    },
    /// A text, piece by piece.
    Stream(String),
    /// A text, all at once.
    Say(String),
    Ask(Box<Request>),
    Large {
        bytes: usize,
        kind: Large,
    },
    Updates {
        count: u64,
        kind: Update,
    },
    /// Two code blocks. The last line of each comes in two pieces.
    SplitFences,
    /// What the model does by itself.
    Work,
    /// Nothing until the user stops the turn.
    Silence,
    /// Some short messages at once.
    Messages(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Large {
    Diff,
    File,
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Update {
    Todo,
    Text,
    Tool,
}

/// What the agent's options say about its replies.
#[derive(Debug, Default)]
pub struct Replies {
    pub streamed: Option<String>,
    /// Used one by one before `settled`.
    pub next: Vec<String>,
    pub settled: Option<String>,
}

impl Replies {
    fn take(&mut self) -> Option<Script> {
        if let Some(text) = &self.streamed {
            return Some(Script::Stream(text.clone()));
        }
        if !self.next.is_empty() {
            return Some(Script::Say(self.next.remove(0)));
        }
        self.settled.clone().map(Script::Say)
    }
}

impl Script {
    /// The first thing that fits wins, in the same order as in the original.
    pub fn of(prompt: &str, turn: &str, replies: &mut Replies) -> Self {
        let plain = plain(prompt);
        if plain.contains("withhold synthetic user message until interrupted") {
            return Self::Silence;
        }
        let messages = "assistant messages before synthetic user message";
        if let Some((count, _)) = emits(&plain).find(|(_, rest)| rest.starts_with(messages)) {
            return Self::Messages(count.min(500));
        }
        if asks_for(&plain, "turn failure") {
            return Self::Fail;
        }
        if prompt == "Stream separate Thinking paragraphs." {
            return Self::Think;
        }
        const LONGEST: Duration = Duration::from_secs(30 * 60);
        if let Some(time) = time_after(&plain, "hold a running shell tool call for ") {
            return Self::Hold(time.min(LONGEST));
        }
        if let Some(time) = time_after(&plain, "start a background shell command for ") {
            return Self::Background(time.min(LONGEST));
        }
        for (name, speaks_first) in [("claude", false), ("codex", true)] {
            if plain.contains(&format!(
                "replay a {name}-shaped foreground shell tool call"
            )) {
                return Self::Replay { speaks_first };
            }
        }
        if let Some(reply) = replies.take() {
            return reply;
        }
        if let Some(text) = title_and_branch(prompt).or_else(|| image(prompt)) {
            return Self::Say(text);
        }
        if let Some(request) = request_for(&plain, turn) {
            return Self::Ask(Box::new(request));
        }
        if let Some(script) = emits(&plain).find_map(|(count, rest)| large(count, rest)) {
            return script;
        }
        if let Some(script) = emits(&plain).find_map(|(count, rest)| updates(count, rest)) {
            return script;
        }
        if plain.contains("stream a code block with a split closing fence") {
            return Self::SplitFences;
        }
        Self::Work
    }
}

/// How long the provider waits before it does anything.
pub fn delay(prompt: &str) -> Duration {
    const LONGEST: Duration = Duration::from_secs(2);
    time_after(&plain(prompt), "delay synthetic user message by ")
        .unwrap_or_default()
        .min(LONGEST)
}

/// Lower case, with one space between words, so that a few comparisons are enough.
pub fn plain(prompt: &str) -> String {
    let words: Vec<_> = prompt.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// Whether a plain prompt has "emit synthetic" or "emit a synthetic", and then `what`.
pub fn asks_for(prompt: &str, what: &str) -> bool {
    ["emit synthetic", "emit a synthetic"]
        .iter()
        .any(|start| prompt.contains(&format!("{start} {what}")))
}

/// Every number after "emit" that is not 0, with the words after it.
fn emits(prompt: &str) -> impl Iterator<Item = (u64, &str)> {
    prompt.match_indices("emit ").filter_map(|(at, word)| {
        let (count, rest) = prompt[at + word.len()..].split_once(' ')?;
        let digits = count.bytes().all(|byte| byte.is_ascii_digit());
        let count = count.parse().ok().filter(|count| *count > 0)?;
        digits.then_some((count, rest))
    })
}

fn time_after(prompt: &str, words: &str) -> Option<Duration> {
    let (_, rest) = prompt.split_once(words)?;
    let time = rest.split_once("ms")?.0;
    time.parse().ok().map(Duration::from_millis)
}

fn large(count: u64, rest: &str) -> Option<Script> {
    const MOST: u64 = 1_000_000;
    let rest = rest.strip_prefix("byte ").unwrap_or(rest);
    let rest = rest.strip_prefix("large ").unwrap_or(rest);
    let (kind, rest) = rest.split_once(' ')?;
    let kind = match kind {
        "diff" => Large::Diff,
        "file" => Large::File,
        "image" => Large::Image,
        _ => return None,
    };
    let rest = rest.strip_prefix("agent stream ")?;
    let bytes = usize::try_from(count.min(MOST)).ok()?;
    (rest.starts_with("update") || rest.starts_with("payload"))
        .then_some(Script::Large { bytes, kind })
}

fn updates(count: u64, rest: &str) -> Option<Script> {
    let (kind, rest) = if let Some(rest) = rest.strip_prefix("coalesced ") {
        (Update::Text, rest)
    } else if let Some(rest) = rest.strip_prefix("tool ") {
        (Update::Tool, rest)
    } else {
        (Update::Todo, rest)
    };
    let count = count.min(5_000);
    rest.starts_with("agent stream updates")
        .then_some(Script::Updates { count, kind })
}

/// Paseo asks a provider for the name of a workspace in this way.
fn title_and_branch(prompt: &str) -> Option<String> {
    let has = |text| prompt.contains(text);
    let both = has("\"title\"") && has("\"branch\"");
    let by_name = has("Generate a title and a git branch name for a coding agent")
        && (has("Return JSON only with fields 'title' and 'branch'.")
            || has("\"title\"")
            || has("\"branch\""));
    let by_form = has("You must respond with JSON only that matches this JSON Schema") && both;
    if !by_name && !by_form {
        return None;
    }
    let inside = |tag: &str| {
        let (_, rest) = prompt.split_once(&format!("<{tag}>\n"))?;
        Some(rest.split_once(&format!("\n</{tag}>"))?.0.trim())
    };
    let seed = inside("user-prompt").or_else(|| inside("attachments"));
    let line = seed.and_then(|seed| seed.lines().map(str::trim).find(|line| !line.is_empty()));
    let quotes = ['"', '\'', '`'];
    let line = line.unwrap_or("Mock task").trim_matches(quotes);
    let words: Vec<_> = line.split_whitespace().collect();
    let title: String = words.join(" ").chars().take(80).collect();
    let title = title.trim();
    let lower = title.to_lowercase();
    let parts = lower.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit());
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    let or = |text: &str, other: &str| match text {
        "" => other.to_owned(),
        text => text.to_owned(),
    };
    let answer = json!({
        "title": or(title, "Mock task"),
        "branch": or(&parts.join("-"), "mock-task"),
    });
    Some(answer.to_string())
}

/// The Markdown of an image that the message wants back.
fn image(prompt: &str) -> Option<String> {
    const START: &str = "emit settled assistant image markdown:";
    let start = prompt.get(..START.len())?;
    let image = prompt.get(START.len()..)?.trim();
    let (label, target) = image.strip_prefix("![")?.split_once("](")?;
    let whole = !label.contains([']', '\r', '\n'])
        && target.len() > 1
        && target.ends_with(')')
        && !target.contains(['\r', '\n']);
    (start.eq_ignore_ascii_case(START) && whole).then(|| image.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(prompt: &str) -> Script {
        Script::of(prompt, "t", &mut Replies::default())
    }

    #[test]
    fn the_message_chooses_what_happens() {
        let updates = |count, kind| Script::Updates { count, kind };
        let say = |text: &str| Script::Say(text.into());
        for (prompt, script) in [
            ("Say hello", Script::Work),
            ("Please emit a synthetic turn failure.", Script::Fail),
            ("Emit synthetic", Script::Work),
            (
                "Hold a running shell tool call for 1500ms",
                Script::Hold(Duration::from_millis(1_500)),
            ),
            ("Hold a running shell tool call for a while", Script::Work),
            (
                "Replay a codex-shaped foreground shell tool call while the user steers this turn.",
                Script::Replay { speaks_first: true },
            ),
            ("Emit 3 tool agent stream updates", updates(3, Update::Tool)),
            (
                "image-0: emit  1 coalesced agent stream updates",
                updates(1, Update::Text),
            ),
            (
                "Please emit 9000 agent stream updates.",
                updates(5_000, Update::Todo),
            ),
            ("emit 0 agent stream updates", Script::Work),
            (
                "Emit 2000000 byte large diff agent stream payload",
                Script::Large {
                    bytes: 1_000_000,
                    kind: Large::Diff,
                },
            ),
            (
                "Emit 205 assistant messages before synthetic user message.",
                Script::Messages(205),
            ),
            (
                "Emit settled assistant image Markdown: ![A picture](a (1).png)",
                say("![A picture](a (1).png)"),
            ),
            (
                "Stream a code block with a split closing fence",
                Script::SplitFences,
            ),
        ] {
            assert_eq!(of(prompt), script, "{prompt}");
        }
        assert_eq!(
            delay("Delay synthetic user message by 9000ms."),
            Duration::from_secs(2)
        );
        assert_eq!(delay("Say hello"), Duration::ZERO);
    }

    #[test]
    fn chosen_replies_come_before_what_the_message_says() {
        let mut replies = Replies {
            next: vec!["one".into(), "two".into()],
            settled: Some("rest".into()),
            ..Replies::default()
        };
        let mut next = || Script::of("Emit 3 tool agent stream updates", "t", &mut replies);
        for text in ["one", "two", "rest", "rest"] {
            assert_eq!(next(), Script::Say(text.into()));
        }
        assert_eq!(
            Script::of("emit synthetic turn failure", "t", &mut replies),
            Script::Fail
        );
    }

    #[test]
    fn a_workspace_gets_a_name() {
        let prompt = "Generate a title and a git branch name for a coding agent.\n\
                      Return JSON only with fields 'title' and 'branch'.\n\
                      <user-prompt>\n\n\"Fix  the Login page!\"\nmore\n</user-prompt>";
        let answer = r#"{"title":"Fix the Login page!","branch":"fix-the-login-page"}"#;
        assert_eq!(of(prompt), Script::Say(answer.into()));
    }
}
