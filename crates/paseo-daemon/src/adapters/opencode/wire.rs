//! What OpenCode's server says, as far as the daemon reads it. The names are OpenCode's.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// Most answers are inside of this.
#[derive(Debug, Deserialize)]
pub struct Answer<T> {
    pub data: T,
}

/// One page of a list.
#[derive(Debug, Deserialize)]
pub struct Page<T> {
    pub data: Vec<T>,
    #[serde(default)]
    pub cursor: Cursor,
}

#[derive(Debug, Default, Deserialize)]
pub struct Cursor {
    pub next: Option<String>,
}

/// JavaScript has no whole numbers, so any number is taken here.
fn whole<'de, D: Deserializer<'de>>(from: D) -> Result<u64, D::Error> {
    // This never goes below 0 or above the largest number.
    f64::deserialize(from).map(|number| number as u64)
}

fn some_whole<'de, D: Deserializer<'de>>(from: D) -> Result<Option<u64>, D::Error> {
    let number = Option::<f64>::deserialize(from)?;
    Ok(number.map(|number| number as u64))
}

/// One source of the user's settings.
#[derive(Debug, Deserialize)]
pub struct ConfigEntry {
    #[serde(rename = "type")]
    pub kind: String,
    pub path: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRef {
    pub id: String,
    #[serde(rename = "providerID")]
    pub provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

impl ModelRef {
    /// The model's name in Paseo.
    pub fn name(&self) -> String {
        format!("{}/{}", self.provider, self.id)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Tokens {
    #[serde(default, deserialize_with = "whole")]
    pub input: u64,
    #[serde(default, deserialize_with = "whole")]
    pub output: u64,
    #[serde(default, deserialize_with = "whole")]
    pub reasoning: u64,
    #[serde(default)]
    pub cache: CachedTokens,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct CachedTokens {
    #[serde(default, deserialize_with = "whole")]
    pub read: u64,
    #[serde(default, deserialize_with = "whole")]
    pub write: u64,
}

impl Tokens {
    /// How much of the model's memory they fill.
    pub fn sum(&self) -> u64 {
        let cached = self.cache.read.saturating_add(self.cache.write);
        let said = self.output.saturating_add(self.reasoning);
        self.input.saturating_add(said).saturating_add(cached)
    }
}

/// How the last turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    Succeeded,
    Failed,
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Session {
    pub id: String,
    #[serde(rename = "parentID")]
    pub parent: Option<String>,
    pub agent: Option<String>,
    pub model: Option<ModelRef>,
    #[serde(default)]
    pub cost: f64,
    #[serde(default)]
    pub tokens: Tokens,
    pub outcome: Option<End>,
    pub time: SessionTime,
    pub title: Option<String>,
    pub location: Location,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Location {
    pub directory: String,
}

/// In milliseconds, like all times here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct SessionTime {
    #[serde(default, deserialize_with = "whole")]
    pub updated: u64,
    /// When the last turn began.
    #[serde(default, deserialize_with = "some_whole")]
    pub busy: Option<u64>,
    /// When the last turn ended.
    #[serde(default, deserialize_with = "some_whole")]
    pub idle: Option<u64>,
    #[serde(default, deserialize_with = "some_whole")]
    pub archived: Option<u64>,
}

/// Why something failed.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Problem {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub message: String,
    #[serde(default, deserialize_with = "some_whole")]
    pub status: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Message {
    pub id: String,
    #[serde(default)]
    pub time: MessageTime,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct MessageTime {
    #[serde(default, deserialize_with = "whole")]
    pub created: u64,
    #[serde(rename = "firstToken", default, deserialize_with = "some_whole")]
    pub first_token: Option<u64>,
    #[serde(default, deserialize_with = "some_whole")]
    pub streamed: Option<u64>,
    #[serde(default, deserialize_with = "some_whole")]
    pub completed: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Kind {
    User {
        #[serde(default)]
        text: String,
        #[serde(default)]
        metadata: Map<String, Value>,
    },
    /// A message that OpenCode wrote in the user's place.
    Synthetic,
    Assistant(Box<Assistant>),
    Compaction {
        status: String,
    },
    /// The end of a turn.
    Idle {
        outcome: Option<End>,
        error: Option<Problem>,
    },
    #[serde(other)]
    Other,
}

/// One answer of the model.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Assistant {
    pub model: Option<ModelRef>,
    #[serde(default)]
    pub content: Vec<Part>,
    pub cost: Option<f64>,
    pub tokens: Option<Tokens>,
    pub error: Option<Problem>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Part {
    Text {
        text: String,
    },
    Reasoning {
        text: String,
    },
    Tool(Box<ToolUse>),
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToolUse {
    pub id: String,
    pub name: String,
    pub state: ToolState,
    #[serde(default)]
    pub time: ToolTime,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct ToolTime {
    #[serde(default, deserialize_with = "some_whole")]
    pub ran: Option<u64>,
    #[serde(default, deserialize_with = "some_whole")]
    pub completed: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToolState {
    pub status: Progress,
    /// A piece of JSON while the model still writes it.
    #[serde(default)]
    pub input: Value,
    #[serde(default)]
    pub content: Vec<Output>,
    pub metadata: Option<Map<String, Value>>,
    pub error: Option<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Progress {
    Streaming,
    Running,
    Completed,
    Error,
}

impl Progress {
    pub fn is_over(self) -> bool {
        matches!(self, Self::Completed | Self::Error)
    }
}

/// Something that a tool gave back.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Output {
    Text {
        text: String,
    },
    File {
        uri: String,
        #[serde(default)]
        mime: String,
        name: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub mode: String,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Model {
    pub id: String,
    #[serde(rename = "providerID")]
    pub provider: String,
    pub name: String,
    #[serde(default)]
    pub capabilities: Abilities,
    #[serde(default)]
    pub variants: Vec<Variant>,
    #[serde(default)]
    pub enabled: bool,
    pub limit: Limit,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Abilities {
    #[serde(default)]
    pub tools: bool,
    /// What the model can read.
    #[serde(default)]
    pub input: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Variant {
    pub id: String,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Limit {
    #[serde(deserialize_with = "whole")]
    pub context: u64,
}

/// A command or a skill.
#[derive(Debug, Clone, Deserialize)]
pub struct Named {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub description: Option<String>,
}

/// OpenCode waits for a permission.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Permission {
    pub id: String,
    pub action: String,
    #[serde(default)]
    pub resources: Vec<String>,
    #[serde(default)]
    pub metadata: Option<Map<String, Value>>,
    pub message: Option<String>,
}

/// OpenCode waits for answers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Form {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub fields: Vec<Question>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Question {
    #[serde(default)]
    pub key: String,
    pub title: Option<String>,
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub options: Option<Vec<Choice>>,
    #[serde(default)]
    pub custom: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A command that runs, in the background or not.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Shell {
    pub id: String,
    pub status: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub metadata: Map<String, Value>,
}

/// Something that happened on the server.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Event {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, deserialize_with = "whole")]
    pub created: u64,
    #[serde(default)]
    pub data: Map<String, Value>,
    pub durable: Option<Durable>,
}

/// The event's place among those that the server keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Durable {
    #[serde(deserialize_with = "whole")]
    pub seq: u64,
}

impl Event {
    pub fn text(&self, name: &str) -> &str {
        let text = self.data.get(name).and_then(Value::as_str);
        text.unwrap_or_default()
    }

    /// Reads one part of the event.
    pub fn part<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        let part = self.data.get(name)?;
        serde_json::from_value(part.clone()).ok()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn messages_are_read_whatever_their_kind_is() {
        let read = |message: Value| serde_json::from_value::<Message>(message).unwrap();
        let answer = read(json!({
            "id": "msg_2", "type": "assistant", "agent": "build",
            "time": { "created": 5, "completed": 9.5 },
            "model": { "id": "m", "providerID": "p", "variant": "default" },
            "content": [
                { "type": "text", "text": "Hi" },
                { "type": "tool", "id": "call_1", "name": "read", "time": { "created": 6 },
                  "state": { "status": "streaming", "input": "{\"pa" } },
                { "type": "later" },
            ],
            "tokens": { "input": 3, "output": 4, "reasoning": 1,
                        "cache": { "read": 2, "write": 0 } },
        }));
        assert_eq!(answer.time.completed, Some(9));
        let Kind::Assistant(assistant) = answer.kind else {
            panic!("not an answer");
        };
        assert_eq!(assistant.tokens.unwrap().sum(), 10);
        assert_eq!(assistant.content[2], Part::Other);
        let Part::Tool(tool) = &assistant.content[1] else {
            panic!("not a tool");
        };
        assert_eq!(tool.state.input, json!("{\"pa"));
        let idle = read(json!({ "id": "i", "time": { "created": 1 }, "type": "idle",
                                "outcome": "interrupted" }));
        let end = Some(End::Interrupted);
        assert!(matches!(idle.kind, Kind::Idle { outcome, .. } if outcome == end));
        let new = read(json!({ "id": "x", "type": "agent-selected", "agent": "plan" }));
        assert_eq!((new.id.as_str(), new.kind), ("x", Kind::Other));
    }
}
