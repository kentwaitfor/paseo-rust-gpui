//! A conversation as text for another agent, which goes on from there or only looks.

use std::fmt::Write;

use serde_json::Value;

use super::shelf::Kind;
use super::{DELIVERED, Entry, History, Item, Shelf, ToolCall, ToolStatus};

/// All lengths count as JavaScript does, in units of UTF-16.
pub(super) const LIMIT: usize = 100_000;
pub(super) const LONGEST_NAME: usize = 1_000;
const LONGEST_SUMMARY: usize = 200;
const LONGEST_INPUT: usize = 400;
pub(super) const LEFT_OUT: &str = "[Earlier chat history omitted]\n";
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
pub fn items_until<S: Shelf>(
    history: &History<S>,
    end: End,
) -> Result<Option<Vec<Item>>, S::Error> {
    let last = match end {
        End::Now => Some(u64::MAX),
        End::Row(seq) => {
            let mut entries = history.outlines().iter();
            entries.any(|entry| entry.seq_end == seq).then_some(seq)
        }
        End::Message(id) => end_of(history, id)?,
    };
    let Some(last) = last else {
        return Ok(None);
    };
    let entries = history.select(|entry| {
        let is_call = matches!(entry.kind, Kind::Call { .. });
        entry.seq_end <= last || (is_call && entry.seq_start <= last)
    })?;
    let items = entries.into_iter().map(|entry| match entry.item {
        Item::ToolCall(mut call) if entry.seq_end > last => {
            call.status = ToolStatus::Running;
            call.error = None;
            Item::ToolCall(call)
        }
        item => item,
    });
    Ok(Some(items.collect()))
}

/// The last row of the last message from the agent with this id.
fn end_of<S: Shelf>(history: &History<S>, id: &str) -> Result<Option<u64>, S::Error> {
    for (index, outline) in history.outlines().iter().enumerate().rev() {
        if outline.kind == Kind::Assistant
            && let Some(Entry { item, seq_end, .. }) = history.read_one(index)?
            && matches!(&item, Item::AssistantMessage { message_id: Some(known), .. } if known == id)
        {
            return Ok(Some(seq_end));
        }
    }
    Ok(None)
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
        let room = LIMIT - length(&text) - length(end);
        text.push_str(&fit(&parts, room, false).text);
    }
    text + end
}

/// What the agent did lately, as text: the last `limit` entries, or all of them with 0.
pub fn activity<S: Shelf>(history: &History<S>, limit: usize) -> Result<String, S::Error> {
    let total = history.len();
    let shown = if limit == 0 { total } else { limit.min(total) };
    let noun = if total == 1 { "activity" } else { "activities" };
    let head = if shown < total {
        format!("Showing {shown} of {total} {noun} (limited to {limit})")
    } else {
        format!("Showing all {total} {noun}")
    };
    let recent = history.latest(shown)?;
    let recent = told(recent.iter().map(|entry| &entry.item));
    Ok(format!("{head}\n\n{recent}"))
}

/// What an agent did, as text.
pub fn told<'a>(items: impl Iterator<Item = &'a Item>) -> String {
    let parts: Vec<_> = items.flat_map(all_parts).collect();
    match parts.is_empty() {
        true => "No activity to display.".into(),
        false => parts.join("\n"),
    }
}

/// What an item says to somebody who looks at the agent's work.
pub(super) fn all_parts(item: &Item) -> Vec<String> {
    let labeled = |label: &str, text: &str| match text.trim() {
        "" => vec![],
        text => vec![format!("{label}{text}")],
    };
    let field = |name| match item {
        Item::Other(fields) => fields.get(name).and_then(Value::as_str).unwrap_or_default(),
        _ => "",
    };
    match item {
        Item::AssistantMessage { text, .. } => labeled("", text),
        Item::Reasoning { text } => labeled("[Thought] ", text),
        Item::ToolCall(call) => match input_of(call) {
            Some(input) => vec![format!("[{}] {input}", display(call).0)],
            None => parts(item),
        },
        Item::Todo { items } => {
            let tasks = items.iter().map(|task| {
                let mark = if task.completed { "x" } else { " " };
                format!("- [{mark}] {}", task.text)
            });
            std::iter::once("[Tasks]".into()).chain(tasks).collect()
        }
        Item::Error { message } => vec![format!("[Error] {message}")],
        Item::Other(_) => match item.kind() {
            "compaction" if field("status") == "completed" => vec!["[Compacted]".into()],
            "provider_switch" => vec![format!(
                "[Switched provider: {} -> {}]",
                field("fromProvider"),
                field("toProvider")
            )],
            _ => vec![],
        },
        Item::UserMessage { .. } => parts(item),
    }
}

/// What a tool from outside got, if only that says what the call was about.
fn input_of(call: &ToolCall) -> Option<String> {
    let name = call.name.trim().to_lowercase();
    let pieces: Vec<_> = name.split("__").filter(|piece| !piece.is_empty()).collect();
    let mut words = name.split(|letter: char| !letter.is_ascii_alphanumeric());
    let outside = call.mcp.is_some()
        || name.contains(['.', ':', '/'])
        || pieces.len() >= 3
        || matches!(&*pieces, [_, tool] if tool.contains('_'))
        || words.rfind(|word| !word.is_empty()) == Some("speak");
    if !outside || call.detail["type"] != "unknown" {
        return None;
    }
    let input = call.detail.get("input")?.to_string();
    Some(match length(&input) {
        0..=LONGEST_INPUT => input,
        _ => format!("{}...", start(&input, LONGEST_INPUT)),
    })
}

/// What an item says. Thoughts, tasks and errors are not told.
pub(super) fn parts(item: &Item) -> Vec<String> {
    match item {
        Item::UserMessage { text, .. } => vec![format!("[User] {}", text.trim())],
        Item::AssistantMessage { text, .. } => match text.trim() {
            "" => vec![],
            text => vec![format!("[Assistant] {text}")],
        },
        Item::ToolCall(call) => {
            if let Some(message) = call
                .agent_message
                .as_ref()
                .map(|all| Value::from(all.clone()))
                && message["event"] == "message"
            {
                let sender = &message["sender"];
                let name = sender["title"].as_str().or(sender["id"].as_str());
                let mut parts = vec![format!("[Message received] {}", name.unwrap_or_default())];
                let text = message["text"].as_str().unwrap_or_default().trim();
                parts.extend((!text.is_empty()).then(|| text.to_owned()));
                return parts;
            }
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

/// Parts of a conversation as one text.
pub(super) struct Fitted {
    pub text: String,
    /// How many parts it has.
    pub count: usize,
    /// Some did not fit.
    pub cut: bool,
}

/// The newest parts that fit, one on each line. If not even the last one fits, its middle goes.
/// `more` says that there were older ones, which the text then tells too.
pub(super) fn fit(parts: &[String], limit: usize, more: bool) -> Fitted {
    let before = if more { LEFT_OUT } else { "" };
    let all = parts.iter().map(|part| length(part) + 1).sum::<usize>();
    if length(before) + all <= limit + 1 {
        return Fitted {
            text: before.to_owned() + &parts.join("\n"),
            count: parts.len(),
            cut: false,
        };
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
    Fitted {
        text: LEFT_OUT.to_owned() + &kept.join("\n"),
        count: kept.len(),
        cut: true,
    }
}

pub(super) fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The first `most` units, without half a letter at the end.
pub(super) fn start(text: &str, most: usize) -> &str {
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
            history.append("mock", item, Some("turn"), "now").unwrap();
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
    fn a_message_from_an_agent_is_told_with_its_sender() {
        let call = json!({
            "callId": "paseo-agent-message:1", "name": "agent_message", "status": "completed",
            "error": null, "detail": { "type": "plain_text", "label": "Lead", "text": "Go." },
            "agentMessage": {
                "event": "message", "sender": { "id": "a", "title": "Lead" }, "text": " Go.\n"
            },
        });
        let call: ToolCall = serde_json::from_value(call).unwrap();
        let text = retell(&[call.into()], None, "");
        assert!(
            text.contains("\n\n[Message received] Lead\nGo.\n</"),
            "{text}"
        );
    }

    #[test]
    fn activity_shows_everything_that_the_agent_did() {
        let task = |text: &str, completed| crate::timeline::Task {
            id: None,
            text: text.into(),
            status: None,
            completed,
            active_form: None,
        };
        let other = |fields: Value| Item::Other(fields.as_object().unwrap().clone());
        let history = history(vec![
            asked("Build"),
            Item::Reasoning {
                text: " Hm ".into(),
            },
            call(
                "mcp__box__open",
                ToolStatus::Completed,
                json!({ "type": "unknown", "input": { "a": 1 }, "output": null }),
            ),
            call(
                "odd",
                ToolStatus::Completed,
                json!({ "type": "unknown", "input": 1 }),
            ),
            Item::Todo {
                items: vec![task("one", true), task("two", false)],
            },
            other(json!({ "type": "compaction", "status": "loading" })),
            Item::Error {
                message: "broken".into(),
            },
            said("Done.", "a"),
        ]);
        assert_eq!(
            activity(&history, 0).unwrap(),
            "Showing all 8 activities\n\n[User] Build\n[Thought] Hm\n[mcp__box__open] \
             {\"a\":1}\n[Odd]\n[Tasks]\n- [x] one\n- [ ] two\n[Error] broken\nDone."
        );
        assert_eq!(
            activity(&history, 2).unwrap(),
            "Showing 2 of 8 activities (limited to 2)\n\n[Error] broken\nDone."
        );
        let empty = History::new("e".into());
        assert_eq!(
            activity(&empty, 3).unwrap(),
            "Showing all 0 activities\n\nNo activity to display."
        );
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
        let until = |end| items_until(&history, end).unwrap();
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
