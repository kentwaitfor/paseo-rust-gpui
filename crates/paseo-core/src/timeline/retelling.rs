//! A conversation as text for another agent, which goes on from there.

use std::fmt::Write;

use serde_json::Value;

use super::{DELIVERED, History, Item, ToolCall, ToolStatus};

/// All lengths count as JavaScript does, in units of UTF-16.
const LIMIT: usize = 100_000;
const LONGEST_NAME: usize = 1_000;
const LONGEST_SUMMARY: usize = 200;
const LEFT_OUT: &str = "[Earlier chat history omitted]\n";
const CUT: &str = "\n[Message truncated]\n";

/// Where a retelling ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End<'a> {
    Now,
    /// The entry whose last row has this number.
    Row(u64),
    /// The last message from the agent with this id.
    Message(&'a str),
}

/// The items of a conversation up to `end`. `None` if the conversation has no such place.
///
/// A tool call that began before the end and changed after it counts as still running,
/// because only its latest state is kept.
pub fn items_until(history: &History, end: End) -> Option<Vec<Item>> {
    let entries = history.entries();
    let last = match end {
        End::Now => return Some(entries.iter().map(|entry| entry.item.clone()).collect()),
        End::Row(seq) => entries.iter().find(|entry| entry.seq_end == seq),
        End::Message(id) => entries.iter().rev().find(|entry| {
            matches!(&entry.item, Item::AssistantMessage { message_id: Some(known), .. } if known == id)
        }),
    }?;
    let items = entries.iter().filter_map(|entry| match &entry.item {
        item if entry.seq_end <= last.seq_end => Some(item.clone()),
        Item::ToolCall(call) if entry.seq_start <= last.seq_end => {
            let mut call = call.clone();
            call.status = ToolStatus::Running;
            call.error = None;
            Some(Item::ToolCall(call))
        }
        _ => None,
    });
    Some(items.collect())
}

/// The messages and tool calls as text. The oldest are left out if there are too many.
pub fn retell(items: &[Item], title: Option<&str>, folder: &str) -> String {
    let mut text = "<chat-history-summary>\nChat history from a previous Paseo agent.".to_owned();
    let known = [("Source agent", title), ("Source directory", Some(folder))];
    for (label, name) in known {
        if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
            // Writing to a string cannot fail.
            let _ = write!(text, "\n{label}: {}", start(name, LONGEST_NAME));
        }
    }
    text.push_str("\n\n");
    let end = "\n</chat-history-summary>";
    let parts: Vec<_> = items.iter().flat_map(parts).collect();
    if parts.is_empty() {
        text.push_str("No chat history to display.");
    } else {
        text.push_str(&fit(&parts, LIMIT - length(&text) - length(end)));
    }
    text + end
}

/// What an item says. Thoughts, tasks and errors are not told.
fn parts(item: &Item) -> Vec<String> {
    match item {
        Item::UserMessage { text, .. } => vec![format!("[User] {}", text.trim())],
        Item::AssistantMessage { text, .. } => match text.trim() {
            "" => vec![],
            text => vec![format!("[Assistant] {text}")],
        },
        Item::ToolCall(call) => {
            let (name, summary) = display(call);
            let summary = summary.unwrap_or_default();
            let summary = summary.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut parts = vec![match &*summary {
                "" => format!("[{name}]"),
                all if length(all) <= LONGEST_SUMMARY => format!("[{name}] {all}"),
                long => format!("[{name}] {}...", start(long, LONGEST_SUMMARY - 3)),
            }];
            // What the daemon brought counts like a message from a person.
            if DELIVERED.contains(&&*call.name) && call.detail["type"] == "plain_text" {
                let text = call.detail["text"].as_str().unwrap_or_default().trim();
                parts.extend((!text.is_empty()).then(|| text.to_owned()));
            }
            parts
        }
        _ => vec![],
    }
}

/// What a tool call is called, and what it is about.
fn display(call: &ToolCall) -> (String, Option<&str>) {
    let detail = |key: &str| call.detail[key].as_str();
    let some = |text: Option<&'_ str>| text.is_some_and(|text| !text.is_empty());
    let kind = detail("type").unwrap_or_default();
    match (&*call.name.trim().to_lowercase(), kind) {
        ("task", "unknown") => {
            let metadata = call.metadata.as_ref();
            let activity = metadata.and_then(|metadata| metadata.get("subAgentActivity"));
            return ("Task".into(), activity.and_then(Value::as_str));
        }
        ("thinking", "unknown") => return ("Thinking".into(), None),
        ("terminal", _) => {
            let summary = match kind {
                "shell" => "command",
                "read" | "edit" | "write" => "filePath",
                "search" => "query",
                "fetch" => "url",
                "worktree_setup" => "branchName",
                "sub_agent" => "description",
                _ => "label",
            };
            return ("Terminal".into(), detail(summary));
        }
        _ => {}
    }
    let (name, summary) = match kind {
        "shell" => ("Shell", "command"),
        "read" => ("Read", "filePath"),
        "edit" => ("Edit", "filePath"),
        "write" => ("Write", "filePath"),
        "search" => ("Search", "query"),
        "fetch" => ("Fetch", "url"),
        "worktree_setup" => ("Worktree setup", "branchName"),
        "sub_agent" => {
            let name = detail("subAgentType").filter(|name| some(Some(name)));
            (name.unwrap_or("Task"), "description")
        }
        "plan" => return ("Plan".into(), None),
        "plain_text" => return (tool_name(call), detail("label")),
        _ => return (tool_name(call), None),
    };
    (name.into(), detail(summary))
}

fn tool_name(call: &ToolCall) -> String {
    if let Some(mcp) = &call.mcp {
        return format!("{}.{}", mcp.server, mcp.tool);
    }
    let name = call.name.trim();
    if name.is_empty() {
        return call.name.clone();
    }
    if name.contains([':', '.', '/']) || name.contains("__") {
        return name.into();
    }
    let words = name.split(['_', '-', ' ']).filter(|word| !word.is_empty());
    let words = words.collect::<Vec<_>>().join(" ").to_lowercase();
    let mut letters = words.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// The newest parts that fit, one on each line. If not even the last one fits, its middle goes.
fn fit(parts: &[String], limit: usize) -> String {
    let all = parts.iter().map(|part| length(part) + 1).sum::<usize>();
    if all <= limit + 1 {
        return parts.join("\n");
    }
    let mut left = limit.saturating_sub(length(LEFT_OUT));
    let mut kept = vec![];
    for part in parts.iter().rev() {
        let size = length(part) + usize::from(!kept.is_empty());
        if size > left {
            if kept.is_empty() {
                let room = left.saturating_sub(length(CUT));
                let head = room.div_ceil(2);
                kept.push(format!(
                    "{}{CUT}{}",
                    start(part, head),
                    end(part, room - head)
                ));
            }
            break;
        }
        kept.push(part.clone());
        left -= size;
    }
    kept.reverse();
    LEFT_OUT.to_owned() + &kept.join("\n")
}

fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The first `most` units, without half a letter at the end.
fn start(text: &str, most: usize) -> &str {
    let mut length = 0;
    let cut = text.char_indices().find(|(_, letter)| {
        length += letter.len_utf16();
        length > most
    });
    cut.map_or(text, |(at, _)| &text[..at])
}

/// The last `most` units, without half a letter at the start.
fn end(text: &str, most: usize) -> &str {
    let mut length = 0;
    let cut = text.char_indices().rev().find(|(_, letter)| {
        length += letter.len_utf16();
        length > most
    });
    cut.map_or(text, |(at, letter)| &text[at + letter.len_utf8()..])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn said(text: &str, id: &str) -> Item {
        Item::AssistantMessage {
            text: text.into(),
            message_id: Some(id.into()),
        }
    }

    fn asked(text: &str) -> Item {
        Item::UserMessage {
            text: text.into(),
            message_id: None,
            client_message_id: None,
            images: vec![],
        }
    }

    fn call(name: &str, status: ToolStatus, detail: Value) -> Item {
        let call = ToolCall {
            call_id: name.into(),
            agent_message: None,
            name: name.into(),
            mcp: None,
            status,
            error: None,
            detail,
            metadata: None,
        };
        call.into()
    }

    fn history(items: Vec<Item>) -> History {
        let mut history = History::new("epoch".into());
        for item in items {
            history.append("mock", item, Some("turn"), "now");
        }
        history
    }

    #[test]
    fn a_retelling_has_the_messages_and_what_the_tools_did() {
        let items = [
            asked(" Fix it \n"),
            Item::Reasoning { text: "Hm".into() },
            call(
                "Bash",
                ToolStatus::Completed,
                json!({ "type": "shell", "command": "ls\n  -l" }),
            ),
            call(
                "my_own-tool",
                ToolStatus::Failed,
                json!({ "type": "unknown" }),
            ),
            said("  ", "a"),
            said("Done.", "b"),
        ];
        let expected = "<chat-history-summary>\nChat history from a previous Paseo agent.\n\
             Source agent: Fixing\nSource directory: /top/work\n\n\
             [User] Fix it\n[Shell] ls -l\n[My own tool]\n[Assistant] Done.\n\
             </chat-history-summary>";
        assert_eq!(retell(&items, Some(" Fixing "), "/top/work"), expected);
        let nothing = retell(&[], None, "/top/work");
        assert!(nothing.contains("work\n\nNo chat history to display.\n</"));
    }

    #[test]
    fn a_retelling_ends_where_it_should() {
        let shell = json!({ "type": "shell", "command": "make" });
        let history = history(vec![
            asked("Build"),
            call("Bash", ToolStatus::Running, shell.clone()),
            said("Started.", "a"),
            call("Bash", ToolStatus::Completed, shell),
            said("Built.", "b"),
        ]);
        let until = |end| items_until(&history, end);
        assert_eq!(until(End::Now).unwrap().len(), 4);
        let first = until(End::Message("a")).unwrap();
        assert_eq!(first, until(End::Row(3)).unwrap());
        assert_eq!(first.len(), 3);
        assert!(
            matches!(&first[1], Item::ToolCall(call) if call.status == ToolStatus::Running),
            "it ended only later"
        );
        assert_eq!(until(End::Message("c")), None);
        assert_eq!(until(End::Row(2)), None, "the call goes on after it");
    }

    #[test]
    fn a_long_conversation_loses_its_beginning() {
        let items = [
            asked(&"first".repeat(20)),
            asked(&"é".repeat(LIMIT - 200)),
            asked("last"),
        ];
        let text = retell(&items, None, "");
        assert!(text.contains("\n\n[Earlier chat history omitted]\n[User] é"));
        assert!(!text.contains("first") && text.contains("é\n[User] last\n</"));

        let text = retell(&[asked(&"😀".repeat(LIMIT))], None, "");
        assert!(
            text.contains("omitted]\n[User] 😀") && text.contains("😀\n[Message truncated]\n😀")
        );
        assert!((LIMIT - 2..=LIMIT).contains(&length(&text)));
    }
}
