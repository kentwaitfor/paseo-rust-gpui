//! Turns a saved conversation into the rows that it would have had in Paseo.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use paseo_core::agents::subagents::Change;
use paseo_core::timeline::Item;
use serde_json::Value;

use super::background::Notice;
use super::conversation::compacted;
use super::rewind::Anchors;
use super::saved_subagents::{self, Restored, Saved};
use super::subagents::{HANDBACK, card};
use super::tasks::Tasks;
use super::text::is_noise;
use super::tools::{self, Tools};
use super::transcripts::{is_own, is_true, records, words};
use crate::providers::Row;

/// What is in a saved conversation.
#[derive(Default)]
pub struct Replayed {
    pub rows: Vec<Row>,
    /// What the helpers did.
    pub subagents: Vec<Change>,
    /// The helpers that Claude may wake up again.
    pub helpers: Vec<Restored>,
    pub anchors: Anchors,
    pub tasks: Tasks,
}

impl Replayed {
    /// The names of the user's messages.
    pub fn messages(&self) -> Vec<String> {
        let messages = self.rows.iter().filter_map(|row| match &row.item {
            Item::UserMessage { message_id, .. } => message_id.clone(),
            _ => None,
        });
        messages.collect()
    }
}

/// Reads a conversation, and what its helpers did.
pub fn read(file: &Path, cwd: &str) -> io::Result<Replayed> {
    let mut replay = Replay::new(cwd);
    let mut saved = saved_subagents::read(file, &mut replay)?;
    let mut rows = vec![];
    let mut anchors = Anchors::default();
    replay.begins();
    records(file, |record| {
        if is_true(&record["isSidechain"]) {
            return;
        }
        let at = time(&record["timestamp"]);
        if let Some(call) = Notice::from_record(&record).and_then(|notice| notice.call) {
            if saved.ids.contains(&call) {
                return;
            }
            if let Some(owner) = saved.makers.get(&call).cloned() {
                for item in replay.items(&record) {
                    saved.say(&owner, item, at.clone());
                }
                return;
            }
        }
        anchors.look(&record);
        let items = replay.tasks.look(&record).into_iter();
        let said = replay.items(&record).into_iter();
        let items: Vec<_> = items.chain(said.map(|item| named(item, &saved))).collect();
        rows.extend(items.into_iter().map(|item| Row {
            item,
            at: at.clone(),
        }));
    })?;
    // Versions of Claude Code without this folder cannot wake up a helper.
    let wakes = file.with_extension("").join("subagents").is_dir();
    Ok(Replayed {
        rows,
        subagents: saved.changes,
        helpers: if wakes { saved.known } else { vec![] },
        anchors,
        tasks: replay.tasks,
    })
}

/// A call that started a helper says which one.
fn named(item: Item, saved: &Saved) -> Item {
    match item {
        Item::ToolCall(mut call) => {
            if let Some(named) = saved.named.get(&call.call_id) {
                let (title, description) = (&named.title, &named.description);
                call.detail = card(title.as_deref(), description.as_deref());
            }
            Item::ToolCall(call)
        }
        item => item,
    }
}

pub fn time(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    let time: Result<jiff::Timestamp, _> = text.parse();
    time.ok().map(|_| text.into())
}

pub struct Replay {
    tools: Tools,
    tasks: Tasks,
    /// Calls with which a helper handed in its report.
    handbacks: HashSet<String>,
    /// How often each kind of record told about each event.
    notices: HashMap<(&'static str, String), usize>,
}

impl Replay {
    fn new(cwd: &str) -> Self {
        Self {
            tools: Tools::new(cwd.into()),
            tasks: Tasks::default(),
            handbacks: HashSet::new(),
            notices: HashMap::new(),
        }
    }

    /// Has to be called before the first record of each conversation.
    pub fn begins(&mut self) {
        self.notices.clear();
    }

    pub fn items(&mut self, record: &Value) -> Vec<Item> {
        match record["type"].as_str().unwrap_or_default() {
            "system" => self.system(record),
            "queue-operation" => {
                let notice = Notice::from_record(record);
                notice
                    .map(|notice| self.notice("queue", notice))
                    .into_iter()
                    .collect()
            }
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

    fn system(&mut self, record: &Value) -> Vec<Item> {
        match record["subtype"].as_str().unwrap_or_default() {
            "compact_boundary" => vec![compacted(record)],
            "task_notification" => vec![self.notice("system", Notice::from_system(record))],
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

    /// Claude Code writes down when it hears of an event and when it tells Claude. Both become
    /// one row, because they get the same id.
    fn notice(&mut self, from: &'static str, mut notice: Notice) -> Item {
        if let Some(signature) = notice.signature() {
            let count = self.notices.entry((from, signature.clone())).or_default();
            *count += 1;
            notice.id = Some(format!("{signature}_{count}"));
        }
        notice.shown().into()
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
            return vec![self.notice("user", notice)];
        }
        let mut items: Vec<_> = said(content, id(record)).into_iter().collect();
        for block in blocks() {
            // Claude Code's own form of the result does not say which call it is for.
            let own_form = results == 1 && block["type"] == "tool_result";
            let result = if own_form {
                // In a file it has another name than in a message.
                Some(&record["tool_use_result"])
                    .filter(|result| !result.is_null())
                    .unwrap_or(&record["toolUseResult"])
            } else {
                &Value::Null
            };
            items.extend(self.tool(block, result));
        }
        items
    }

    fn assistant(&mut self, record: &Value) -> Vec<Item> {
        let content = &record["message"]["content"];
        let blocks = || content.as_array().into_iter().flatten();
        let is_tool = |block: &Value| {
            let kind = block["type"].as_str().unwrap_or_default();
            kind.to_lowercase().contains("tool")
        };
        // Paseo does not name what stands next to a call.
        let message_id = id(record).filter(|_| !blocks().any(is_tool));
        let answer = |text: &str| {
            let shown = !text.is_empty() && !is_noise(text);
            shown.then(|| Item::AssistantMessage {
                text: text.into(),
                message_id: message_id.clone(),
            })
        };
        if let Some(text) = content.as_str() {
            return answer(text).into_iter().collect();
        }
        let item = |block: &Value| match block["type"].as_str() {
            Some("text") => answer(block["text"].as_str()?),
            Some("thinking") => {
                let text = block["thinking"].as_str().filter(|text| !text.is_empty())?;
                Some(Item::Reasoning { text: text.into() })
            }
            Some("tool_use") if block["name"] == HANDBACK => {
                self.handbacks.insert(block["id"].as_str()?.into());
                let report = block["input"]["message"].as_str();
                answer(report.filter(|report| !report.trim().is_empty())?)
            }
            _ => self.tool(block, &Value::Null),
        };
        blocks().filter_map(item).collect()
    }

    fn tool(&mut self, block: &Value, result: &Value) -> Option<Item> {
        if tools::is_call(block) {
            self.tools.called(block).map(Item::from)
        } else if let Some(call) = block["tool_use_id"].as_str()
            && self.handbacks.remove(call)
        {
            None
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
        read(&file, "/work").unwrap().rows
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
            message_id: None,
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
    fn an_event_is_one_row_however_often_it_is_written_down() {
        let text = |task: &str| {
            format!("<task-notification><task-id>{task}</task-id></task-notification>")
        };
        let heard = |task: &str| json!({ "type": "queue-operation", "content": text(task) });
        let told = |task: &str| json!({ "type": "user", "message": { "content": text(task) } });
        let rows = replay(&[heard("b"), told("b"), heard("b"), told("b"), heard("c")]);
        let ids: Vec<_> = rows
            .iter()
            .map(|row| match &row.item {
                Item::ToolCall(call) => &*call.call_id,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!((ids[0], ids[2]), (ids[1], ids[3]));
        assert_ne!(ids[0], ids[2]);
        assert!(!ids[..4].contains(&ids[4]));
    }
}
