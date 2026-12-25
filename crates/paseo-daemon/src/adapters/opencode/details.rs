//! What OpenCode's tools do, in the form that a conversation shows.

use paseo_core::timeline::{ToolCall, ToolStatus};
use serde_json::{Map, Value, json};

use super::bridge::Tools;
use super::wire::{Output, Progress, ToolUse};

/// Longer changes are cut in the conversation.
const DIFF_LIMIT: usize = 12_000;

/// What a tool gave back: the text for the conversation, and the pictures in it.
#[derive(Debug, Default, PartialEq)]
pub struct Result<'a> {
    text: Option<String>,
    /// Each with its kind.
    pub pictures: Vec<(&'a str, &'a str)>,
}

impl<'a> Result<'a> {
    pub fn of(tool: &'a ToolUse) -> Self {
        let mut pictures = vec![];
        let parts = tool.state.content.iter().map(|part| match part {
            Output::Text { text } => text.as_str(),
            Output::File { uri, mime, .. } if uri.starts_with("data:image/") => {
                pictures.push((uri.as_str(), mime.as_str()));
                "[image]"
            }
            Output::File { uri, .. } => uri,
            Output::Other => "",
        });
        let text = parts.collect::<Vec<_>>().join("\n");
        Self {
            text: (!tool.state.content.is_empty()).then_some(text),
            pictures,
        }
    }
}

/// `None` if the call has no id to show it under.
pub fn shown(tool: &ToolUse, result: &Result<'_>, tools: Option<&Tools>) -> Option<ToolCall> {
    let id = tool.id.trim();
    let name = tool.name.trim();
    if id.is_empty() || tool.name.is_empty() {
        return None;
    }
    let state = &tool.state;
    let status = match state.status {
        Progress::Streaming | Progress::Running => ToolStatus::Running,
        Progress::Completed => ToolStatus::Completed,
        Progress::Error => ToolStatus::Failed,
    };
    let error = (status == ToolStatus::Failed).then(|| {
        let known = state.error.clone().filter(|error| !error.is_null());
        known.unwrap_or_else(|| json!({ "message": "Tool call failed" }))
    });
    Some(ToolCall {
        call_id: id.into(),
        agent_message: None,
        name: name.into(),
        mcp: tools.and_then(|tools| tools.identify(name)),
        status,
        error,
        detail: detail(
            name,
            &state.input,
            result.text.as_deref(),
            state.metadata.as_ref(),
        ),
        metadata: state.metadata.clone(),
    })
}

fn detail(
    tool: &str,
    input: &Value,
    output: Option<&str>,
    metadata: Option<&Map<String, Value>>,
) -> Value {
    if tool.eq_ignore_ascii_case("task")
        && let Some(detail) = helper(input, output, metadata)
    {
        return detail;
    }
    let known = input
        .as_object()
        .and_then(|input| known(tool, Input(input), output));
    let known = known.or_else(|| {
        // The input is not complete yet. The row already shows the right kind.
        output.is_none().then(|| early(tool)).flatten()
    });
    known.unwrap_or_else(|| json!({ "type": "unknown", "input": input, "output": output }))
}

/// The detail of a call whose input has not arrived.
fn early(tool: &str) -> Option<Value> {
    Some(match tool {
        "shell" | "bash" | "exec_command" => json!({ "type": "shell", "command": "" }),
        "read" | "read_file" => json!({ "type": "read", "filePath": "" }),
        "write" | "write_file" | "create_file" => json!({ "type": "write", "filePath": "" }),
        "edit" | "apply_patch" | "patch" | "apply_diff" => {
            json!({ "type": "edit", "filePath": "" })
        }
        "search" | "grep" | "glob" | "web_search" => {
            json!({ "type": "search", "query": "", "toolName": tool })
        }
        _ => return None,
    })
}

/// `None` if the input is not in a form that the tool is known for.
fn known(tool: &str, input: Input<'_>, output: Option<&str>) -> Option<Value> {
    let mut detail = Map::new();
    let mut set = |name: &str, value: Option<Value>| {
        if let Some(value) = value {
            detail.insert(name.into(), value);
        }
    };
    let output = output.filter(|output| !output.is_empty());
    match tool {
        "shell" | "bash" | "exec_command" => {
            set("type", Some("shell".into()));
            set("command", Some(input.command()?.into()));
            let cwd = input.text(&["cwd"])?.or(input.text(&["directory"])?);
            set("cwd", cwd.map(Value::from));
            set("output", output.map(Value::from));
        }
        "read" | "read_file" => {
            let (offset, limit) = (input.number("offset")?, input.number("limit")?);
            set("type", Some("read".into()));
            set("filePath", Some(input.path()?.into()));
            let content = output.map(|output| tagged(output).unwrap_or_else(|| output.into()));
            let content = content.filter(|content| !content.is_empty());
            let plain = content.as_deref().and_then(without_line_numbers);
            let first = plain.as_ref().map(|(_, first)| Value::from(*first));
            let content = plain.map(|(text, _)| text).or(content);
            let content = content.filter(|content| !content.is_empty());
            set("content", content.map(Value::from));
            set("offset", offset.or(first));
            set("limit", limit);
        }
        "write" | "write_file" | "create_file" => {
            set("type", Some("write".into()));
            set("filePath", Some(input.path()?.into()));
            let content = input.text(&["content", "new_content", "newContent"])?;
            set("content", content.map(Value::from));
        }
        "edit" | "apply_patch" | "patch" | "apply_diff" => {
            let change = (tool != "patch").then(|| input.change()).flatten();
            let patch = || {
                let patch = matches!(tool, "patch" | "apply_patch");
                patch.then(|| input.patch()).flatten()
            };
            let change = change.or_else(patch)?;
            set("type", Some("edit".into()));
            let path = change.path.trim();
            set(
                "filePath",
                Some(path).filter(|path| !path.is_empty()).map(Value::from),
            );
            if path.is_empty() {
                return None;
            }
            set("oldString", change.old.map(Value::from));
            set("newString", change.new.map(Value::from));
            set("unifiedDiff", change.diff.map(|diff| cut(&diff).into()));
        }
        "search" | "grep" | "glob" | "web_search" => {
            set("type", Some("search".into()));
            let query = ["query", "q", "pattern"];
            let query = query.iter().find_map(|name| input.0.get(*name)?.as_str());
            let query = query.filter(|query| !query.is_empty())?;
            set("query", Some(query.into()));
            set("toolName", Some(tool.into()));
            if tool == "grep" && output.is_some() {
                set("content", output.map(Value::from));
                set("numFiles", Some(0.into()));
            }
        }
        "skill" => {
            let skill = input.0.get("name")?.as_str()?.trim();
            if skill.is_empty() {
                return None;
            }
            set("type", Some("plain_text".into()));
            set("label", Some(skill.into()));
            set("icon", Some("sparkles".into()));
            set("text", output.map(Value::from));
        }
        _ => return None,
    }
    Some(Value::Object(detail))
}

/// A task for another agent.
fn helper(
    input: &Value,
    output: Option<&str>,
    metadata: Option<&Map<String, Value>>,
) -> Option<Value> {
    let input = input.as_object()?;
    let plain = |value: Option<&Value>| {
        let words: Vec<_> = value?.as_str()?.split_whitespace().collect();
        (!words.is_empty()).then(|| words.join(" "))
    };
    let kind = input.get("subagent_type").filter(|kind| !kind.is_null());
    let kind = plain(kind.or_else(|| input.get("subAgentType")));
    let description = plain(input.get("description"));
    if kind.is_none() && description.is_none() {
        return None;
    }
    let session = plain(metadata.and_then(|metadata| metadata.get("sessionId")));
    let session = session.or_else(|| output.and_then(helper_session));
    let mut detail = json!({ "type": "sub_agent" });
    let parts = [
        ("subAgentType", kind),
        ("description", description),
        ("childSessionId", session),
    ];
    for (name, value) in parts {
        if let Some(value) = value {
            detail[name] = value.into();
        }
    }
    detail["log"] = "".into();
    detail["actions"] = json!([]);
    Some(detail)
}

/// Reads a line such as `task_id: ses_1`.
fn helper_session(output: &str) -> Option<String> {
    let lower = output.to_ascii_lowercase();
    lower.match_indices("task_id:").find_map(|(at, name)| {
        let inside_a_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if output[..at].ends_with(inside_a_word) {
            return None;
        }
        let rest = output[at + name.len()..].trim_start();
        let (head, rest) = rest.split_at_checked(4)?;
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric());
        let id = &rest[..end.unwrap_or(rest.len())];
        (head.eq_ignore_ascii_case("ses_") && !id.is_empty()).then(|| format!("{head}{id}"))
    })
}

struct Change<'a> {
    path: String,
    old: Option<&'a str>,
    new: Option<&'a str>,
    diff: Option<String>,
}

#[derive(Clone, Copy)]
struct Input<'a>(&'a Map<String, Value>);

impl<'a> Input<'a> {
    /// The first of these members that is not empty. The outer `None` means that one of them is
    /// not a text.
    fn text(self, names: &[&str]) -> Option<Option<&'a str>> {
        let mut found = None;
        for name in names {
            if let Some(value) = self.0.get(*name) {
                let text = value.as_str()?;
                found = found.or(Some(text).filter(|text| !text.is_empty()));
            }
        }
        Some(found)
    }

    fn number(self, name: &str) -> Option<Option<Value>> {
        match self.0.get(name) {
            None => Some(None),
            Some(value) => value.is_number().then(|| Some(value.clone())),
        }
    }

    fn path(self) -> Option<&'a str> {
        let names = ["path", "file_path", "filePath"];
        let path = names.iter().find_map(|name| self.0.get(*name)?.as_str())?;
        Some(path.trim()).filter(|path| !path.is_empty())
    }

    fn command(self) -> Option<String> {
        let command = match self.0.get("command").or_else(|| self.0.get("cmd"))? {
            Value::String(command) => command.clone(),
            Value::Array(words) => {
                let words: Option<Vec<_>> = words.iter().map(Value::as_str).collect();
                let words = words?.into_iter().map(str::trim);
                let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
                words.join(" ")
            }
            _ => return None,
        };
        Some(command).filter(|command| !command.is_empty())
    }

    fn change(self) -> Option<Change<'a>> {
        let is_text = |name: &str| self.0.get(name).is_some_and(Value::is_string);
        let own = is_text("filePath")
            .then(|| {
                let old = self.text(&["oldString"])?;
                let new = self.text(&["newString"])?;
                Some(("filePath", old, new))
            })
            .flatten();
        let own = own.or_else(|| {
            let all = ["path", "oldString", "newString"].into_iter().all(is_text);
            let read = || Some((self.text(&["oldString"])?, self.text(&["newString"])?));
            let (old, new) = all.then(read).flatten()?;
            Some(("path", old, new))
        });
        if let Some((name, old, new)) = own {
            let path = self.0.get(name)?.as_str()?.into();
            let diff = None;
            return Some(Change {
                path,
                old,
                new,
                diff,
            });
        }
        let new = [
            "new_string",
            "new_str",
            "newContent",
            "new_content",
            "content",
        ];
        let diff = self.text(&["patch", "diff", "unified_diff", "unifiedDiff"])?;
        Some(Change {
            path: self.path()?.into(),
            old: self.text(&["old_string", "old_str", "oldContent", "old_content"])?,
            new: self.text(&new)?,
            diff: diff.map(str::to_owned),
        })
    }

    fn patch(self) -> Option<Change<'a>> {
        let patch = self.0.get("patchText")?.as_str()?;
        let mut paths = patch.lines().filter_map(directive).map(|(_, path)| path);
        let path = paths.find(|path| !path.is_empty()).unwrap_or_default();
        Some(Change {
            path: path.into(),
            old: None,
            new: None,
            diff: Some(unified(patch)).filter(|diff| !diff.is_empty()),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Deed {
    Add,
    Update,
    Delete,
}

/// A line that says what happens to a file.
fn directive(line: &str) -> Option<(Deed, &str)> {
    let line = line.trim();
    let kinds = [
        ("*** Add File:", Deed::Add),
        ("*** Update File:", Deed::Update),
        ("*** Delete File:", Deed::Delete),
    ];
    kinds.into_iter().find_map(|(name, deed)| {
        let path = line.strip_prefix(name)?;
        Some((deed, path.trim()))
    })
}

/// The patch in the form that Git shows.
fn unified(patch: &str) -> String {
    let mut lines: Vec<String> = vec![];
    let normal = patch.replace("\r\n", "\n");
    for line in normal.split('\n') {
        if let Some((deed, path)) = directive(line) {
            let path = path.trim_matches(['"', '\'']);
            if path.is_empty() {
                continue;
            }
            if lines.last().is_some_and(|last| !last.is_empty()) {
                lines.push(String::new());
            }
            let side = |there: bool, side: &str| match there {
                true => format!("{side}/{path}"),
                false => "/dev/null".into(),
            };
            lines.push(format!("diff --git a/{path} b/{path}"));
            lines.push(format!("--- {}", side(deed != Deed::Add, "a")));
            lines.push(format!("+++ {}", side(deed != Deed::Delete, "b")));
            continue;
        }
        let kept = ["@@", "+", "-", " ", "\\ No newline at end of file"];
        if kept.iter().any(|start| line.starts_with(start)) && !is_frame(line.trim()) {
            lines.push(line.into());
        }
    }
    let unified = lines.join("\n");
    let unified = unified.trim();
    if unified.is_empty() { patch } else { unified }.into()
}

/// A line that only holds the patch together.
fn is_frame(line: &str) -> bool {
    matches!(
        line,
        "*** Begin Patch" | "*** End Patch" | "*** End of File"
    ) || line.starts_with("*** Move to:")
}

/// The content of a file that is wrapped in tags. `None` if there are none.
fn tagged(output: &str) -> Option<String> {
    let output = output.trim();
    if !output.starts_with("<path>") {
        return None;
    }
    let lower = output.to_ascii_lowercase();
    let start = lower.find("<content>")? + "<content>".len();
    let end = start + lower[start..].find("</content>")?;
    let content = &output[start..end];
    let first = content
        .strip_prefix("\r\n")
        .or_else(|| content.strip_prefix('\n'));
    let content = first.unwrap_or(content);
    let last = content
        .strip_suffix("\r\n")
        .or_else(|| content.strip_suffix('\n'));
    Some(plain_letters(last.unwrap_or(content)))
}

/// Replaces the names that XML has for some letters.
fn plain_letters(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        plain.push_str(&rest[..at]);
        rest = &rest[at..];
        let name = rest.find(';').map(|end| &rest[1..end]);
        let letter = name.and_then(|name| match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            name => {
                let number = name.strip_prefix('#')?;
                let (digits, base) = match number.strip_prefix('x') {
                    Some(digits) => (digits, 16),
                    None => (number, 10),
                };
                let digits = Some(digits).filter(|digits| !digits.starts_with('+'))?;
                char::from_u32(u32::from_str_radix(digits, base).ok()?)
            }
        });
        let (letter, length) = match (letter, name) {
            (Some(letter), Some(name)) => (letter, name.len() + 2),
            _ => ('&', 1),
        };
        plain.push(letter);
        rest = &rest[length..];
    }
    plain + rest
}

/// Takes away a number and a tab before each line. Returns the text and the first number, or
/// `None` if this is not such a text.
fn without_line_numbers(text: &str) -> Option<(String, u64)> {
    let text = text.replace("\r\n", "\n");
    let mut lines = vec![];
    let (mut filled, mut numbered) = (0_usize, 0_usize);
    let mut first = None;
    let mut last: Option<u64> = None;
    for line in text.split('\n') {
        if line.is_empty() {
            lines.push(line);
            continue;
        }
        filled += 1;
        let parts = line.trim_start().split_once('\t');
        let number = parts.and_then(|(number, rest)| {
            let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
            Some((number.parse::<u64>().ok().filter(|_| digits)?, rest))
        });
        let Some((number, rest)) = number else {
            first?;
            lines.push(line);
            continue;
        };
        if last.is_some_and(|last| last.checked_add(1) != Some(number)) {
            return None;
        }
        first = first.or(Some(number));
        last = Some(number);
        numbered += 1;
        lines.push(rest);
    }
    let first = first?;
    (numbered * 2 >= filled).then(|| (lines.join("\n"), first))
}

fn cut(diff: &str) -> String {
    match diff.char_indices().nth(DIFF_LIMIT) {
        None => diff.into(),
        Some((end, _)) => {
            let rest = diff[end..].chars().count();
            format!("{}\n...[truncated {rest} chars]", &diff[..end])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(tool: &str, input: Value, output: &str) -> Value {
        detail(tool, &input, Some(output), None)
    }

    #[test]
    fn a_tool_keeps_its_kind_while_its_input_arrives() {
        let early = |tool: &str| detail(tool, &json!("{\"comm"), None, None);
        assert_eq!(early("shell"), json!({ "type": "shell", "command": "" }));
        assert_eq!(early("patch"), json!({ "type": "edit", "filePath": "" }));
        let unknown = json!({ "type": "unknown", "input": "{\"comm", "output": null });
        assert_eq!(early("skill"), unknown);
        let late = done("shell", json!({ "cmd": 1 }), "x");
        assert_eq!(late["type"], "unknown");
    }

    #[test]
    fn opencodes_own_tools_are_known() {
        let shell = done("shell", json!({ "command": "ls", "cwd": "/top" }), "a\n");
        let expected = json!({ "type": "shell", "command": "ls", "cwd": "/top", "output": "a\n" });
        assert_eq!(shell, expected);
        let change = json!({ "path": "a.txt", "oldString": "", "newString": "b" });
        let expected = json!({ "type": "edit", "filePath": "a.txt", "newString": "b" });
        assert_eq!(done("edit", change, "ok"), expected);
        let grep = done("grep", json!({ "pattern": "x" }), "a:1");
        let expected = json!({
            "type": "search", "query": "x", "toolName": "grep", "content": "a:1", "numFiles": 0,
        });
        assert_eq!(grep, expected);
        let glob = done("glob", json!({ "pattern": "*" }), "a");
        let expected = json!({ "type": "search", "query": "*", "toolName": "glob" });
        assert_eq!(glob, expected);
        let skill = done("skill", json!({ "id": "greet" }), "x");
        assert_eq!(skill["type"], "unknown");
    }

    #[test]
    fn a_read_file_loses_its_tags_and_numbers() {
        let read = |output: &str| done("read", json!({ "path": "a" }), output);
        let text = "<path>/top/a</path>\n<content>\n1 &lt; 2 &#38; &no;\n</content>";
        assert_eq!(read(text)["content"], "1 < 2 & &no;");
        let numbered = read("  7\tfn a() {\n  8\t}\n");
        let expected =
            json!({ "type": "read", "filePath": "a", "content": "fn a() {\n}\n", "offset": 7 });
        assert_eq!(numbered, expected);
    }

    #[test]
    fn a_patch_looks_like_git() {
        let patch = "*** Begin Patch\n*** Update File: a.txt\n@@\n-one\n+two\n*** Add File: b\n+x\n\
                     *** End Patch";
        let detail = done("patch", json!({ "patchText": patch }), "ok");
        let diff = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@\n-one\n+two\n\n\
                    diff --git a/b b/b\n--- /dev/null\n+++ b/b\n+x";
        let expected = json!({ "type": "edit", "filePath": "a.txt", "unifiedDiff": diff });
        assert_eq!(detail, expected);
    }

    #[test]
    fn a_task_names_its_own_conversation() {
        let input = json!({ "description": " look\n around ", "subagent_type": "explore" });
        let detail = detail("Task", &input, Some("Task_ID: ses_1a (done)"), None);
        let expected = json!({
            "type": "sub_agent", "subAgentType": "explore", "description": "look around",
            "childSessionId": "ses_1a", "log": "", "actions": [],
        });
        assert_eq!(detail, expected);
    }

    #[test]
    fn pictures_are_taken_out_of_the_result() {
        let tool = json!({
            "id": " c ", "name": "shot",
            "state": { "status": "error", "input": {}, "content": [
                { "type": "text", "text": "a" },
                { "type": "file", "uri": "data:image/png;base64,AA==", "mime": "image/png" },
                { "type": "file", "uri": "file:///top/b", "mime": "text/plain" },
            ] },
        });
        let tool: ToolUse = serde_json::from_value(tool).unwrap();
        let result = Result::of(&tool);
        assert_eq!(
            result.pictures,
            [("data:image/png;base64,AA==", "image/png")]
        );
        let call = shown(&tool, &result, None).unwrap();
        assert_eq!(
            (call.call_id.as_str(), call.status),
            ("c", ToolStatus::Failed)
        );
        assert_eq!(call.error, Some(json!({ "message": "Tool call failed" })));
        assert_eq!(call.detail["output"], "a\n[image]\nfile:///top/b");
    }
}
