//! What a call of one of Paseo's tools shows when it is open.

use std::cmp::Ordering;

use paseo_client::chat::ToolCall;
use serde_json::{Map, Value};

use super::{known, leaf};
use crate::call::Section;
use crate::json::number;
use crate::work::capitalized;

/// `None` if it is not one of Paseo's tools.
pub(crate) fn sections(call: &ToolCall, input: &Value, output: &Value) -> Option<Vec<Section>> {
    if call.name.is_empty() {
        return None;
    }
    let name = leaf(&call.name, call.mcp.as_ref()).filter(|name| !name.is_empty())?;
    let tool = known(&name);
    let prompt = tool.and_then(|tool| tool.prompt);
    let mut sections = vec![];
    let text = prompt.and_then(|prompt| input[prompt].as_str());
    if let Some(text) = text.filter(|text| !text.is_empty()) {
        sections.push(Section::Prose {
            title: "Prompt",
            text: text.into(),
        });
    }
    let order = tool.map_or(&[][..], |tool| tool.order);
    let results = tool.and_then(|tool| tool.results);
    let details = fields(input, order, |key| Some(key) != prompt);
    let result = fields(&unwrapped(output), results.unwrap_or_default(), |key| {
        results.is_none_or(|results| results.contains(&key))
    });
    for (title, fields) in [("Details", details), ("Result", result)] {
        if !fields.is_empty() {
            sections.push(Section::Fields { title, fields });
        }
    }
    Some(sections)
}

/// What the tool answered, without what MCP puts around it.
fn unwrapped(output: &Value) -> Value {
    if let Some(content) = output.get("structuredContent") {
        return content.clone();
    }
    if let Some([only]) = output["content"].as_array().map(Vec::as_slice)
        && only["type"] == "text"
    {
        let text = &only["text"];
        let read = text
            .as_str()
            .and_then(|text| serde_json::from_str(text).ok());
        return read
            .filter(|read: &Value| !read.is_null())
            .unwrap_or_else(|| text.clone());
    }
    output.clone()
}

fn fields(value: &Value, order: &[&str], shows: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let Value::Object(object) = value else {
        let text = if value.is_null() {
            String::new()
        } else {
            told(value)
        };
        return if text.is_empty() {
            vec![]
        } else {
            vec![("Value".into(), text)]
        };
    };
    let mut keys: Vec<_> = object.keys().filter(|key| shows(key)).collect();
    let rank = |key: &str| {
        order
            .iter()
            .position(|first| *first == key)
            .unwrap_or(usize::MAX)
    };
    keys.sort_by(|one, two| rank(one).cmp(&rank(two)).then_with(|| compare(one, two)));
    let field = |key: &String| (named(key), told(&object[key]));
    keys.into_iter().map(field).collect()
}

/// As a dictionary has them: signs, digits, letters, and small letters before capital ones.
fn compare(one: &str, two: &str) -> Ordering {
    let kind = |char: char| match char {
        '_' => (0, 0),
        '-' => (0, 1),
        '0'..='9' => (2, 0),
        char if char.is_alphabetic() => (3, 0),
        _ => (1, 0),
    };
    let key = |text: &str| -> Vec<_> {
        let lower = text.chars().flat_map(char::to_lowercase);
        lower.map(|char| (kind(char), char)).collect()
    };
    let capitals = |text: &str| -> Vec<_> { text.chars().map(char::is_uppercase).collect() };
    key(one)
        .cmp(&key(two))
        .then_with(|| capitals(one).cmp(&capitals(two)))
}

fn told(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "Yes".into(),
        Value::Bool(false) => "No".into(),
        Value::String(text) => text.clone(),
        Value::Number(_) => number(value),
        Value::Array(list) => {
            let lines = list.iter().map(|item| format!("• {}", indented(item)));
            joined(lines)
        }
        Value::Object(fields) => joined(entries(fields)),
    }
}

fn entries(fields: &Map<String, Value>) -> impl Iterator<Item = String> {
    let entry = |(key, value): (&String, &Value)| format!("{}: {}", named(key), indented(value));
    fields.iter().map(entry)
}

fn joined(lines: impl Iterator<Item = String>) -> String {
    let lines: Vec<_> = lines.collect();
    if lines.is_empty() {
        "None".into()
    } else {
        lines.join("\n")
    }
}

fn indented(value: &Value) -> String {
    told(value).replace('\n', "\n  ")
}

/// A field in words, such as "New branch" for `branchName`.
fn named(key: &str) -> String {
    if let Some((_, name)) = NAMES.iter().find(|(known, _)| *known == key) {
        return (*name).into();
    }
    let mut words = String::new();
    let mut before = ' ';
    for char in key.chars() {
        let starts_word =
            char.is_ascii_uppercase() && (before.is_ascii_lowercase() || before.is_ascii_digit());
        if starts_word {
            words.push(' ');
        }
        words.push(if matches!(char, '.' | '_' | '-') {
            ' '
        } else {
            char
        });
        before = char;
    }
    let words: Vec<_> = words.split(' ').filter(|word| !word.is_empty()).collect();
    capitalized(&words.join(" ").to_lowercase())
}

const NAMES: &[(&str, &str)] = &[
    ("agentId", "Agent"),
    ("archivedAgentIds", "Archived agents"),
    ("archiveOnFinish", "Archive on finish"),
    ("baseBranch", "Base branch"),
    ("branchName", "New branch"),
    ("browserId", "Browser tab"),
    ("clearExpires", "Clear expiry"),
    ("currentModeId", "Current mode"),
    ("cwd", "Working directory"),
    ("deltaX", "Horizontal delta"),
    ("deltaY", "Vertical delta"),
    ("detached", "Detached"),
    ("doubleClick", "Double click"),
    ("expiresIn", "Expires in"),
    ("expiresAt", "Expires"),
    ("filePaths", "Files"),
    ("fullPage", "Full page"),
    ("initialPrompt", "Prompt"),
    ("id", "ID"),
    ("lastMessage", "Last message"),
    ("maxEntries", "Maximum entries"),
    ("maxRuns", "Maximum runs"),
    ("modeId", "Mode"),
    ("newMode", "New mode"),
    ("nextRunAt", "Next run"),
    ("notifyOnFinish", "Notify on finish"),
    ("internal", "Internal"),
    ("prNumber", "Change request"),
    ("projectId", "Project"),
    ("removedDirectory", "Removed directory"),
    ("requestId", "Request"),
    ("scriptName", "Script"),
    ("serverId", "Host"),
    ("sessionMode", "Session mode"),
    ("sinceHours", "Since (hours)"),
    ("sourceRef", "Source"),
    ("subscribe", "Subscribe"),
    ("subscribed", "Subscribed"),
    ("targetRef", "Target"),
    ("targetStatus", "Status"),
    ("targetWaitingOn", "Waiting on"),
    ("terminalId", "Terminal"),
    ("thinkingOptionId", "Thinking"),
    ("timeoutMs", "Timeout (ms)"),
    ("updateCount", "Updates"),
    ("workspaceId", "Workspace"),
    ("worktreeSlug", "Worktree"),
];
