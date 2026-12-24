//! Turns a saved conversation into the rows that it would have had in Paseo.

use std::collections::HashSet;
use std::io;
use std::path::Path;

use paseo_core::timeline::Item;
use serde_json::Value;

use super::background::Notice;
use super::conversation::compacted;
use super::tasks::Tasks;
use super::text::is_noise;
use super::tools::{self, Tools};
use super::transcripts::{is_own, is_true, lines, words};
use crate::providers::Row;

/// Tools whose work is a conversation of its own.
const HELPERS: [&str; 3] = ["Task", "Agent", "Workflow"];

/// Reads a conversation. What helpers did is left out.
pub fn read(file: &Path, cwd: &str) -> io::Result<Vec<Row>> {
    let mut replay = Replay {
        tools: Tools::new(cwd.into()),
        tasks: Tasks::default(),
        helpers: HashSet::new(),
    };
    let mut rows = vec![];
    lines(file, |line| {
        let Ok(mut record) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if !record.is_object() || is_true(&record["isSidechain"]) {
            return;
        }
        // In a file it has another name than in a message.
        if record["tool_use_result"].is_null() {
            record["tool_use_result"] = record["toolUseResult"].clone();
        }
        let at = time(&record["timestamp"]);
        let items = replay.tasks.look(&record).into_iter();
        let items: Vec<_> = items.chain(replay.items(&record)).collect();
        rows.extend(items.into_iter().map(|item| Row {
            item,
            at: at.clone(),
        }));
    })?;
    Ok(rows)
}

fn time(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    let time: Result<jiff::Timestamp, _> = text.parse();
    time.ok().map(|_| text.into())
}

struct Replay {
    tools: Tools,
    tasks: Tasks,
    /// Calls that started a helper.
    helpers: HashSet<String>,
}

impl Replay {
    fn items(&mut self, record: &Value) -> Vec<Item> {
        match record["type"].as_str().unwrap_or_default() {
            "system" => self.system(record),
            "attachment" => steered(&record["attachment"]).into_iter().collect(),
            kind @ ("user" | "assistant") => {
                let content = &record["message"]["content"];
                if is_true(&record["isCompactSummary"]) || says_nothing(content) {
                    vec![]
                } else if kind == "user" {
                    self.user(record)
                } else {
                    self.assistant(record)
                }
            }
            _ => vec![],
        }
    }

    fn system(&self, record: &Value) -> Vec<Item> {
        match record["subtype"].as_str().unwrap_or_default() {
            "compact_boundary" => vec![compacted(record)],
            "task_notification" => self.notice(Notice::from_system(record)),
            "local_command" if record["commandRun"]["command"] == "goal" => {
                let text = record["content"].as_str().unwrap_or_default();
                let goal = text
                    .strip_prefix("<local-command-stdout>")
                    .and_then(|text| text.strip_suffix("</local-command-stdout>"))
                    .filter(|text| text.starts_with("Goal set: "));
                let said = goal.map(|goal| Item::AssistantMessage {
                    text: goal.trim().into(),
                    message_id: id(record),
                });
                said.into_iter().collect()
            }
            _ => vec![],
        }
    }

    fn notice(&self, notice: Notice) -> Vec<Item> {
        let call = notice.call.as_ref();
        if call.is_some_and(|call| self.helpers.contains(call)) {
            return vec![];
        }
        vec![notice.shown().into()]
    }

    fn user(&mut self, record: &Value) -> Vec<Item> {
        let content = &record["message"]["content"];
        let blocks = || content.as_array().into_iter().flatten();
        let results = blocks()
            .filter(|block| block["type"] == "tool_result")
            .count();
        if is_own(record) && results == 0 {
            return vec![];
        }
        if let Some(notice) = Notice::from_user(record) {
            return self.notice(notice);
        }
        let mut items: Vec<_> = said(content, id(record)).into_iter().collect();
        for block in blocks() {
            // Claude Code's own form of the result does not say which call it is for.
            let own_form = results == 1 && block["type"] == "tool_result";
            let result = if own_form {
                &record["tool_use_result"]
            } else {
                &Value::Null
            };
            items.extend(self.tool(block, result));
        }
        items
    }

    fn assistant(&mut self, record: &Value) -> Vec<Item> {
        let content = &record["message"]["content"];
        let answer = |text: &str| {
            let shown = !text.is_empty() && !is_noise(text);
            shown.then(|| Item::AssistantMessage {
                text: text.into(),
                message_id: id(record),
            })
        };
        if let Some(text) = content.as_str() {
            return answer(text).into_iter().collect();
        }
        let blocks = content.as_array().into_iter().flatten();
        let item = |block: &Value| match block["type"].as_str() {
            Some("text") => answer(block["text"].as_str()?),
            Some("thinking") => {
                let text = block["thinking"].as_str().filter(|text| !text.is_empty())?;
                Some(Item::Reasoning { text: text.into() })
            }
            _ => self.tool(block, &Value::Null),
        };
        blocks.filter_map(item).collect()
    }

    fn tool(&mut self, block: &Value, result: &Value) -> Option<Item> {
        if tools::is_call(block) {
            let name = block["name"].as_str().unwrap_or_default();
            if HELPERS.contains(&name) {
                self.helpers.extend(block["id"].as_str().map(str::to_owned));
            }
            self.tools.called(block).map(Item::from)
        } else if tools::is_result(block) {
            self.tools.finished(block, result).map(Item::from)
        } else {
            None
        }
    }
}

fn id(record: &Value) -> Option<String> {
    let id = record["uuid"].as_str().filter(|id| !id.is_empty());
    id.map(str::to_owned)
}

/// The user's message, without what Claude Code added.
fn said(content: &Value, message_id: Option<String>) -> Option<Item> {
    let text = match content.as_array() {
        None => words(content.as_str()?)?,
        Some(blocks) => {
            let texts = blocks.iter().filter_map(|block| block["text"].as_str());
            texts.filter_map(words).collect::<Vec<_>>().join("\n\n")
        }
    };
    (!text.is_empty()).then_some(Item::UserMessage {
        text,
        message_id,
        client_message_id: None,
        images: vec![],
    })
}

/// A message that the user sent into a running turn.
fn steered(attachment: &Value) -> Option<Item> {
    let message = attachment["type"] == "queued_command" && attachment["commandMode"] == "prompt";
    let id = attachment["source_uuid"].as_str().map(str::trim);
    let id = id.filter(|id| !id.is_empty()).map(str::to_owned);
    said(&attachment["prompt"], id).filter(|_| message)
}

/// Whether there is only text that Claude Code wrote for itself.
fn says_nothing(content: &Value) -> bool {
    let mut texts: Vec<_> = content.as_str().into_iter().collect();
    for block in content.as_array().into_iter().flatten() {
        let full = |text: &&str| !text.trim().is_empty();
        let text = block["text"].as_str().filter(full);
        texts.extend(text.or(block["input"].as_str().filter(full)));
    }
    texts.retain(|text| !text.trim().is_empty());
    !texts.is_empty() && texts.into_iter().all(is_noise)
}

#[cfg(test)]
mod tests {
    use paseo_core::timeline::ToolStatus;
    use serde_json::json;

    use super::*;
    use crate::adapters::files::TestFolder;

    fn replay(records: &[Value]) -> Vec<Row> {
        let test = TestFolder::new();
        let file = test.0.join("one.jsonl");
        let lines: String = records.iter().map(|record| format!("{record}\n")).collect();
        std::fs::write(&file, format!("{lines}{{\"type\":\"user\",\"mess")).unwrap();
        read(&file, "/work").unwrap()
    }

    #[test]
    fn a_saved_conversation_has_the_rows_it_had() {
        let at = "2026-12-24T01:02:03.004Z";
        let rows = replay(&[
            json!({ "type": "user", "uuid": "u1", "timestamp": at, "message": { "content": "Hi" } }),
            json!({ "type": "api-request-blob", "message": { "content": "secret" } }),
            json!({ "type": "assistant", "uuid": "a1", "message": { "content": [
                { "type": "thinking", "thinking": "Hm" },
                { "type": "text", "text": "Yes" },
                { "type": "tool_use", "id": "t1", "name": "Bash", "input": { "command": "ls" } },
            ] } }),
            json!({ "type": "user", "uuid": "u2", "toolUseResult": { "stdout": "a" }, "message": {
                "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": "a" }],
            } }),
            json!({ "type": "attachment", "attachment": {
                "type": "queued_command", "commandMode": "prompt", "prompt": "More",
                "source_uuid": "u3",
            } }),
            json!({ "type": "assistant", "isSidechain": true, "message": { "content": "inner" } }),
            json!({ "type": "user", "isMeta": true, "message": { "content": "own" } }),
        ]);
        assert_eq!(rows[0].at.as_deref(), Some(at));
        let user = |text: &str, id: &str| Item::UserMessage {
            text: text.into(),
            message_id: Some(id.into()),
            client_message_id: None,
            images: vec![],
        };
        assert_eq!(rows[0].item, user("Hi", "u1"));
        assert_eq!(rows[1].item, Item::Reasoning { text: "Hm".into() });
        let yes = Item::AssistantMessage {
            text: "Yes".into(),
            message_id: Some("a1".into()),
        };
        assert_eq!(rows[2].item, yes);
        let states: Vec<_> = rows[3..5]
            .iter()
            .map(|row| match &row.item {
                Item::ToolCall(call) => call.status,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(states, [ToolStatus::Running, ToolStatus::Completed]);
        assert_eq!(rows[5].item, user("More", "u3"));
        assert_eq!(rows.len(), 6);
    }

    #[test]
    fn a_helper_is_not_announced_twice() {
        let notice = |call: &str| {
            json!({ "type": "system", "subtype": "task_notification", "uuid": call,
                    "tool_use_id": call, "status": "completed", "summary": "Done" })
        };
        let rows = replay(&[
            json!({ "type": "assistant", "message": { "content": [
                { "type": "tool_use", "id": "t1", "name": "Agent", "input": {} },
            ] } }),
            notice("t1"),
            notice("t2"),
        ]);
        assert_eq!(rows.len(), 2);
    }
}
