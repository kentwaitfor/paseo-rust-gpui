//! What Claude hears when a command in the background ends.

use paseo_core::timeline::{ToolCall, ToolStatus};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

pub const MARK: &str = "<task-notification>";
pub const END: &str = "</task-notification>";

/// The elements that a notice is made of.
const TAGS: [&str; 7] = [
    "task-id",
    "tool-use-id",
    "tool_use_id",
    "status",
    "summary",
    "output-file",
    "output_file",
];

/// Either a message of its own or a text in the user's place, depending on Claude Code's mood.
#[derive(Default)]
pub struct Notice {
    message: Option<String>,
    /// Names the row, if it is not named after the message.
    pub id: Option<String>,
    pub task: Option<String>,
    /// All tasks that it is about.
    pub tasks: Vec<String>,
    pub call: Option<String>,
    pub status: Option<String>,
    pub summary: Option<String>,
    output_file: Option<String>,
    raw: Option<String>,
}

impl Notice {
    pub fn from_system(message: &Value) -> Self {
        let raw = text(&message["content"]);
        let mut from_raw = raw.as_deref().map(Self::from_text).unwrap_or_default();
        let mut tasks: Vec<_> = text(&message["task_id"]).into_iter().collect();
        from_raw.tasks.retain(|task| !tasks.contains(task));
        tasks.append(&mut from_raw.tasks);
        Self {
            message: text(&message["uuid"]).or_else(|| text(&message["message_id"])),
            id: None,
            task: text(&message["task_id"]).or(from_raw.task),
            tasks,
            call: text(&message["tool_use_id"]).or(from_raw.call),
            status: text(&message["status"]).or(from_raw.status),
            summary: text(&message["summary"]).or(from_raw.summary),
            output_file: text(&message["output_file"]).or(from_raw.output_file),
            raw,
        }
    }

    /// `None` if the user's message is about something else.
    pub fn from_user(message: &Value) -> Option<Self> {
        let content = &message["message"]["content"];
        let raw = match content.as_array() {
            None => text(content),
            Some(blocks) => {
                let parts = |block: &Value| [text(&block["text"]), text(&block["input"])];
                let parts: Vec<_> = blocks.iter().flat_map(parts).flatten().collect();
                Some(parts.join("\n\n"))
            }
        };
        let raw = raw.filter(|raw| raw.contains(MARK))?;
        Some(Self {
            message: text(&message["uuid"]),
            ..Self::from_text(&raw)
        })
    }

    /// Reads any record of a saved conversation. `None` if it is no notice.
    pub fn from_record(record: &Value) -> Option<Self> {
        match record["type"].as_str()? {
            "user" => Self::from_user(record),
            "system" if record["subtype"] == "task_notification" => Some(Self::from_system(record)),
            "queue-operation" => {
                let content = record["content"].as_str()?;
                content.contains(MARK).then(|| Self::from_system(record))
            }
            _ => None,
        }
    }

    fn from_text(raw: &str) -> Self {
        let either = |names: [&str; 2]| names.iter().find_map(|name| tag(raw, name));
        Self {
            message: None,
            id: None,
            task: tag(raw, "task-id"),
            tasks: all(raw, "task-id"),
            call: either(["tool-use-id", "tool_use_id"]),
            status: tag(raw, "status"),
            summary: tag(raw, "summary"),
            output_file: either(["output-file", "output_file"]),
            raw: Some(raw.into()),
        }
    }

    /// The same for every record about one event. `None` if it is about no task.
    pub fn signature(&self) -> Option<String> {
        if self.tasks.is_empty() {
            return None;
        }
        // The rest counts too, because all events of a monitor have one summary.
        let mut rest = self.raw.clone().unwrap_or_default();
        for name in TAGS {
            while let Some((start, end)) = place(&rest, name) {
                rest.replace_range(start..end, "");
            }
        }
        for mark in [MARK, END] {
            rest = rest.replace(mark, "");
        }
        let facts = [&self.call, &self.status, &self.summary, &self.output_file];
        let facts = json!([self.tasks, facts, rest.trim()]).to_string();
        let hash = Sha256::digest(facts);
        Some(
            hash.iter()
                .take(20)
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        )
    }

    pub fn shown(self) -> ToolCall {
        let status = self.status.as_deref().map(str::to_lowercase);
        let (state, error) = match status.as_deref() {
            Some("failed" | "error") => {
                let why = self.summary.as_deref().unwrap_or("Background task failed");
                (ToolStatus::Failed, Some(json!({ "message": why })))
            }
            Some("canceled" | "cancelled") => (ToolStatus::Canceled, None),
            _ => (ToolStatus::Completed, None),
        };
        let label = self.summary.clone().unwrap_or_else(|| match &status {
            Some(status) => format!("Background task {status}"),
            None => "Background task notification".into(),
        });
        let mut detail = json!({ "type": "plain_text", "label": label, "icon": "wrench" });
        if let Some(text) = self.raw.or(self.summary) {
            detail["text"] = text.into();
        }
        let id = self.message.as_deref().or(self.task.as_deref());
        let id = id.map_or_else(|| uuid::Uuid::new_v4().to_string(), plain_id);
        let id = self.id.unwrap_or(id);
        let mut metadata = Map::from_iter([
            ("synthetic".to_owned(), true.into()),
            ("source".to_owned(), "claude_task_notification".into()),
        ]);
        let facts = [
            ("taskId", self.task),
            ("toolUseId", self.call),
            ("status", self.status),
            ("outputFile", self.output_file),
        ];
        for (name, fact) in facts {
            if let Some(fact) = fact {
                metadata.insert(name.into(), fact.into());
            }
        }
        ToolCall {
            call_id: format!("task_notification_{id}"),
            agent_message: None,
            name: "task_notification".into(),
            mcp: None,
            status: state,
            error,
            detail,
            metadata: Some(metadata),
        }
    }
}

/// Puts one line in the place of every run of unusual characters.
fn plain_id(id: &str) -> String {
    let mut plain = String::new();
    let mut replacing = false;
    for c in id.chars() {
        let usual = c.is_ascii_alphanumeric() || "._:-".contains(c);
        if usual || !replacing {
            plain.push(if usual { c } else { '_' });
        }
        replacing = !usual;
    }
    plain
}

/// What an element of a text holds, if it is not empty.
pub fn tag(text: &str, name: &str) -> Option<String> {
    let (start, end) = place(text, name)?;
    let inner = start + name.len() + 2..end - name.len() - 3;
    let value = text[inner].trim();
    (!value.is_empty()).then(|| value.into())
}

/// What all elements with this name hold, each once.
fn all(mut text: &str, name: &str) -> Vec<String> {
    let mut found = vec![];
    while let Some((start, end)) = place(text, name) {
        found.extend(tag(&text[start..end], name).filter(|value| !found.contains(value)));
        text = &text[end..];
    }
    found
}

/// Where an element begins and ends.
fn place(text: &str, name: &str) -> Option<(usize, usize)> {
    // Tags are ASCII, so the places are the same in both.
    let lower = text.to_ascii_lowercase();
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let start = lower.find(&open)?;
    let inside = start + open.len();
    let end = inside + lower[inside..].find(&close)? + close.len();
    Some((start, end))
}

fn text(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_in_the_users_place_is_a_notice() {
        let text = "<task-notification>\n<task-id>b1</task-id>\n<status>failed</status>\n\
                    <summary>It broke</summary></task-notification>";
        let message = json!({ "uuid": "u 1", "message": { "content": text } });
        let call = Notice::from_user(&message).unwrap().shown();
        assert_eq!(call.call_id, "task_notification_u_1");
        assert_eq!(call.status, ToolStatus::Failed);
        assert_eq!(call.error, Some(json!({ "message": "It broke" })));
        assert_eq!(call.detail["text"], text);
        assert_eq!(call.metadata.unwrap()["taskId"], "b1");
        let other = json!({ "message": { "content": "Hello" } });
        assert!(Notice::from_user(&other).is_none());
    }

    #[test]
    fn a_stopped_command_is_no_failure() {
        let message = json!({ "uuid": "u1", "task_id": "b1", "status": "stopped", "summary": "" });
        let call = Notice::from_system(&message).shown();
        assert_eq!(call.status, ToolStatus::Completed);
        assert_eq!(call.detail["label"], "Background task stopped");
    }
}
