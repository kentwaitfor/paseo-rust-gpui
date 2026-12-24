//! What Claude's tools do, in the form that a conversation shows.

use paseo_core::timeline::{McpTool, ToolCall, ToolStatus};
use serde_json::{Map, Value, json};

/// Longer changes are cut in the conversation.
const DIFF_LIMIT: usize = 12_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Shell,
    Read,
    Write,
    Edit,
    /// With the tool's name in the conversation.
    Search(&'static str),
    Fetch,
    Skill,
    Other,
}

impl Kind {
    fn of(tool: &str) -> Self {
        match tool {
            "Bash" | "bash" | "shell" | "exec_command" => Self::Shell,
            "Read" | "read" | "read_file" | "view_file" => Self::Read,
            "Write" | "write" | "write_file" | "create_file" => Self::Write,
            "Edit" | "MultiEdit" | "multi_edit" | "edit" | "apply_patch" | "apply_diff"
            | "str_replace_editor" => Self::Edit,
            "WebSearch" | "web_search" => Self::Search("web_search"),
            "search" => Self::Search("search"),
            "Grep" | "grep" => Self::Search("grep"),
            "Glob" | "glob" => Self::Search("glob"),
            "WebFetch" | "web_fetch" | "WebFetchTool" | "web_fetch_tool" | "webfetch" => {
                Self::Fetch
            }
            "Skill" => Self::Skill,
            _ => Self::Other,
        }
    }
}

/// A tool call as Claude makes it.
#[derive(Debug, Clone, Copy)]
pub struct Call<'a> {
    pub id: &'a str,
    pub tool: &'a str,
    /// `null` if it is not known.
    pub input: &'a Value,
}

/// How far a call came.
pub enum Progress<'a> {
    Running,
    Completed {
        output: Value,
        /// The result in Claude's own form, which has more than the text for the model.
        result: &'a Value,
    },
    Failed(Value),
    Canceled,
}

impl Call<'_> {
    pub fn shown(self, progress: Progress<'_>) -> ToolCall {
        let tool = self.tool.trim();
        let null = Value::Null;
        let (status, output, result, error) = match progress {
            Progress::Running => (ToolStatus::Running, Value::Null, &null, None),
            Progress::Canceled => (ToolStatus::Canceled, Value::Null, &null, None),
            Progress::Failed(error) => (ToolStatus::Failed, Value::Null, &null, Some(error)),
            Progress::Completed { output, result } => (ToolStatus::Completed, output, result, None),
        };
        if tool == "ExitPlanMode"
            && let Some(plan) = self.input["plan"].as_str()
        {
            return self.plan(plan, status);
        }
        ToolCall {
            call_id: self.id.into(),
            agent_message: None,
            name: tool.into(),
            mcp: mcp_tool(tool),
            status,
            error,
            detail: detail(tool, self.input, output, result),
            metadata: None,
        }
    }

    /// The call of a helper with its result, which is in the form that the helper itself got.
    pub fn answered(self, content: &Value, error: Option<Value>) -> ToolCall {
        let null = Value::Null;
        let mut call = self.shown(match error {
            Some(error) => Progress::Failed(error),
            None => Progress::Completed {
                output: Value::Null,
                result: &null,
            },
        });
        if call.detail["type"] != "plan" {
            let kind = Kind::of(self.tool.trim());
            let output = plain_output(kind, content);
            let known = output.and_then(|output| known(kind, self.input, &output));
            call.detail = known.unwrap_or_else(
                || json!({ "type": "unknown", "input": self.input, "output": content }),
            );
        }
        call
    }

    /// A plan is one row from the proposal to the answer. A refusal is no failure.
    fn plan(self, plan: &str, status: ToolStatus) -> ToolCall {
        let running = status == ToolStatus::Running;
        let approved = match status {
            ToolStatus::Completed => Some(true),
            ToolStatus::Failed => Some(false),
            ToolStatus::Running | ToolStatus::Canceled => None,
        };
        let approved = approved.map(|approved| ("approved".to_owned(), approved.into()));
        ToolCall {
            call_id: self.id.into(),
            agent_message: None,
            // Older apps hide the running call by this name while they show the approval.
            name: if running {
                self.tool.trim()
            } else {
                "plan_approval"
            }
            .into(),
            mcp: None,
            status: if status == ToolStatus::Failed {
                ToolStatus::Completed
            } else {
                status
            },
            error: None,
            detail: json!({ "type": "plan", "text": plan }),
            metadata: Some(approved.into_iter().collect()),
        }
    }
}

/// Reads a name such as `mcp__server__tool`.
pub fn mcp_tool(name: &str) -> Option<McpTool> {
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    let known = !server.is_empty() && !tool.is_empty();
    known.then(|| McpTool {
        server: server.into(),
        tool: tool.into(),
    })
}

fn detail(tool: &str, input: &Value, output: Value, result: &Value) -> Value {
    if tool == "AskUserQuestion"
        && let Some(detail) = answered(result)
    {
        return detail;
    }
    let kind = Kind::of(tool);
    let found = (kind == Kind::Search("web_search")).then(|| web_results(result));
    let known = match found.flatten() {
        Some(found) => known(kind, input, &Value::Null).map(|mut detail| {
            if let Some(detail) = detail.as_object_mut() {
                detail.extend(found);
            }
            detail
        }),
        None => known(kind, input, &output),
    };
    let known = known.or_else(|| {
        // The input is not complete yet. The row already shows the right kind.
        let early = output.is_null() && !input.is_null();
        early.then(|| known_kind(kind)).flatten()
    });
    known.unwrap_or_else(|| json!({ "type": "unknown", "input": input, "output": output }))
}

/// Brings the result that a helper got into the form that [`known`] takes. `None` if the tool is
/// not known for such a result, which then is shown as it is.
fn plain_output(kind: Kind, content: &Value) -> Option<Value> {
    if content.is_null() {
        return Some(Value::Null);
    }
    match (kind, content.as_str()) {
        (Kind::Shell | Kind::Skill | Kind::Read, Some(text)) => Some(json!({ "output": text })),
        (Kind::Read, None) => {
            let texts = content.as_array().and_then(|blocks| {
                let texts = blocks.iter().map(|block| block["text"].as_str());
                texts.collect::<Option<Vec<_>>>()
            });
            let mut texts = texts.unwrap_or_default();
            texts.retain(|text| !text.is_empty());
            Some(json!({ "output": texts.join("\n") }))
        }
        (Kind::Write, Some(_)) | (Kind::Search("search"), _) => Some(json!({})),
        _ => None,
    }
}

/// The detail of a call whose input has not arrived.
fn known_kind(kind: Kind) -> Option<Value> {
    Some(match kind {
        Kind::Shell => json!({ "type": "shell", "command": "" }),
        Kind::Read => json!({ "type": "read", "filePath": "" }),
        Kind::Write => json!({ "type": "write", "filePath": "" }),
        Kind::Edit => json!({ "type": "edit", "filePath": "" }),
        Kind::Search(name) => json!({ "type": "search", "query": "", "toolName": name }),
        Kind::Fetch => json!({ "type": "fetch", "url": "" }),
        Kind::Skill | Kind::Other => return None,
    })
}

/// `None` if the input or the output is not in a form that the tool is known for.
fn known(kind: Kind, input: &Value, output: &Value) -> Option<Value> {
    if input.is_null() && output.is_null() {
        return known_kind(kind);
    }
    let input = Input(input.as_object()?);
    let mut detail = Map::new();
    let mut set = |name: &str, value: Option<Value>| {
        if let Some(value) = value {
            detail.insert(name.into(), value);
        }
    };
    // Set by this module, from the text that the tool gave the model.
    let text = |name: &str| output[name].as_str().filter(|text| !text.is_empty());
    match kind {
        Kind::Shell => {
            set("type", Some("shell".into()));
            set("command", Some(input.command()?.into()));
            let cwd = input.text(&["cwd"])?.or(input.text(&["directory"])?);
            set("cwd", cwd.map(Value::from));
            set("output", text("output").map(Value::from));
        }
        Kind::Read => {
            let (offset, limit) = (input.number("offset")?, input.number("limit")?);
            set("type", Some("read".into()));
            set("filePath", Some(input.path()?.into()));
            let content = text("content").or_else(|| text("output"));
            let plain = content.and_then(without_line_numbers);
            let first = plain.as_ref().map(|(_, first)| Value::from(*first));
            let plain = plain.map(|(text, _)| text);
            set(
                "content",
                plain
                    .or_else(|| content.map(str::to_owned))
                    .map(Value::from),
            );
            set("offset", offset.or(first));
            set("limit", limit);
        }
        Kind::Write => {
            set("type", Some("write".into()));
            set("filePath", Some(input.path()?.into()));
            let content = input.text(&["content", "new_content", "newContent"])?;
            set("content", content.or(text("newContent")).map(Value::from));
        }
        Kind::Edit => {
            set("type", Some("edit".into()));
            set("filePath", Some(input.path()?.into()));
            let old = input.text(&["old_string", "old_str", "oldContent", "old_content"])?;
            set("oldString", old.map(Value::from));
            let new = [
                "new_string",
                "new_str",
                "newContent",
                "new_content",
                "content",
            ];
            set("newString", input.text(&new)?.map(Value::from));
            let diff = input.text(&["patch", "diff", "unified_diff", "unifiedDiff"])?;
            set("unifiedDiff", diff.map(|diff| cut(diff).into()));
        }
        Kind::Search(name) => {
            set("type", Some("search".into()));
            let query = ["query", "q", "pattern"];
            let query = query.iter().find_map(|name| input.0.get(*name)?.as_str());
            set(
                "query",
                Some(query.filter(|query| !query.is_empty())?.into()),
            );
            set("toolName", Some(name.into()));
            if name == "grep" && !output.is_null() {
                output["output"].as_str()?;
                set("content", text("output").map(Value::from));
                set("numFiles", Some(0.into()));
            } else if name != "search" && !output.is_null() {
                return None;
            }
        }
        Kind::Fetch => {
            set("type", Some("fetch".into()));
            let url = input.text(&["url"])??;
            set("url", Some(url.into()));
            set("prompt", input.text(&["prompt"])?.map(Value::from));
            if !output.is_null() {
                return None;
            }
        }
        Kind::Skill => {
            set("type", Some("plain_text".into()));
            let skill = input.text(&["skill"])??;
            set("label", Some(skill.into()));
            set("icon", Some("sparkles".into()));
            if !output.is_null() {
                output["output"].as_str()?;
            }
            set("text", text("output").map(Value::from));
        }
        Kind::Other => return None,
    }
    Some(Value::Object(detail))
}

struct Input<'a>(&'a Map<String, Value>);

impl<'a> Input<'a> {
    /// The first of these members that is not empty. The outer `None` means that one of them is
    /// not a text.
    fn text(&self, names: &[&str]) -> Option<Option<&'a str>> {
        let mut found = None;
        for name in names {
            if let Some(value) = self.0.get(*name) {
                let text = value.as_str()?;
                found = found.or(Some(text).filter(|text| !text.is_empty()));
            }
        }
        Some(found)
    }

    fn number(&self, name: &str) -> Option<Option<Value>> {
        match self.0.get(name) {
            None => Some(None),
            Some(value) => value.is_number().then(|| Some(value.clone())),
        }
    }

    fn path(&self) -> Option<&'a str> {
        let names = ["path", "file_path", "filePath"];
        let path = names.iter().find_map(|name| self.0.get(*name)?.as_str())?;
        Some(path.trim()).filter(|path| !path.is_empty())
    }

    fn command(&self) -> Option<String> {
        let command = match self.0.get("command").or_else(|| self.0.get("cmd"))? {
            Value::String(command) => command.clone(),
            Value::Array(words) => {
                let words: Option<Vec<_>> = words.iter().map(Value::as_str).collect();
                let words = words?.into_iter().map(str::trim);
                words
                    .filter(|word| !word.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            }
            _ => return None,
        };
        Some(command).filter(|command| !command.is_empty())
    }
}

/// The questions that the user answered, each with its answer.
fn answered(result: &Value) -> Option<Value> {
    let answers = result["answers"].as_object()?;
    let mut lines = vec![];
    let mut first = None;
    for question in result["questions"].as_array()? {
        let question = question["question"].as_str()?;
        let answer = answers.get(question).and_then(Value::as_str);
        if let Some(answer) = answer.filter(|answer| !answer.trim().is_empty()) {
            first = first.or(Some(question));
            lines.push(format!("{question}\n{answer}"));
        }
    }
    Some(json!({ "type": "plain_text", "label": first?, "text": lines.join("\n\n") }))
}

fn web_results(result: &Value) -> Option<Map<String, Value>> {
    result["query"].as_str()?;
    let seconds = result.get("durationSeconds").filter(|n| n.is_number())?;
    let mut pages = vec![];
    let mut notes = vec![];
    for entry in result["results"].as_array()? {
        match entry {
            Value::String(_) => notes.push(entry.clone()),
            entry => pages.extend(entry["content"].as_array()?.iter().cloned()),
        }
    }
    let mut found = Map::new();
    if !pages.is_empty() {
        found.insert("webResults".into(), pages.into());
    }
    if !notes.is_empty() {
        found.insert("annotations".into(), notes.into());
    }
    found.insert("durationSeconds".into(), seconds.clone());
    Some(found)
}

/// Claude's own reading tool puts a number and a tab before each line. Returns the text without
/// them and the first number, or `None` if this is not such a text.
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

    fn completed(tool: &str, input: Value, output: Value) -> Value {
        let call = Call {
            id: "c",
            tool,
            input: &input,
        };
        let result = &Value::Null;
        call.shown(Progress::Completed { output, result }).detail
    }

    fn running(tool: &str, input: Value) -> ToolCall {
        Call {
            id: "c",
            tool,
            input: &input,
        }
        .shown(Progress::Running)
    }

    #[test]
    fn a_tool_keeps_its_kind_while_its_input_arrives() {
        let detail = running("Bash", json!({})).detail;
        assert_eq!(detail, json!({ "type": "shell", "command": "" }));
        let detail = running("Grep", json!({ "path": "/x" })).detail;
        let empty = json!({ "type": "search", "query": "", "toolName": "grep" });
        assert_eq!(detail, empty);
        let detail = running("Task", json!({ "prompt": "x" })).detail;
        let unknown = json!({ "type": "unknown", "input": { "prompt": "x" }, "output": null });
        assert_eq!(detail, unknown);
    }

    #[test]
    fn line_numbers_become_an_offset() {
        let input = json!({ "file_path": " /x/a.rs " });
        let output = json!({ "type": "file_read", "content": "  7\tfn a() {\n  8\t}\n" });
        let detail = completed("Read", input, output);
        let content = "fn a() {\n}\n";
        let read =
            json!({ "type": "read", "filePath": "/x/a.rs", "content": content, "offset": 7 });
        assert_eq!(detail, read);
        assert!(without_line_numbers("1\ta\n3\tb").is_none());
        assert!(without_line_numbers("name\tvalue").is_none());
        assert!(without_line_numbers("1\ta\nb\nc").is_none());
    }

    #[test]
    fn an_input_in_another_form_is_shown_as_it_is() {
        let detail = completed("Edit", json!({ "file_path": 7 }), json!({ "output": "ok" }));
        assert_eq!(detail["type"], "unknown");
        let detail = completed(
            "Edit",
            json!({ "file_path": "/a", "old_string": "x", "new_string": "" }),
            json!({ "type": "file_edit" }),
        );
        let edit = json!({ "type": "edit", "filePath": "/a", "oldString": "x" });
        assert_eq!(detail, edit);
    }

    #[test]
    fn a_plan_is_one_row_until_its_answer() {
        let input = json!({ "plan": "Do it" });
        let call = Call {
            id: "c",
            tool: "ExitPlanMode",
            input: &input,
        };
        assert_eq!(call.shown(Progress::Running).name, "ExitPlanMode");
        let refused = call.shown(Progress::Failed("no".into()));
        assert_eq!(refused.name, "plan_approval");
        assert_eq!(refused.status, ToolStatus::Completed);
        assert_eq!(refused.error, None);
        assert_eq!(refused.metadata.unwrap()["approved"], false);
    }

    #[test]
    fn an_answered_question_shows_the_answer() {
        let input = json!({ "questions": [] });
        let call = Call {
            id: "c",
            tool: "AskUserQuestion",
            input: &input,
        };
        let result = json!({
            "questions": [{ "question": "Which colour?" }, { "question": "Why?" }],
            "answers": { "Which colour?": "Blue" },
        });
        let done = Progress::Completed {
            output: json!({ "output": "x" }),
            result: &result,
        };
        let shown = json!({
            "type": "plain_text", "label": "Which colour?", "text": "Which colour?\nBlue",
        });
        assert_eq!(call.shown(done).detail, shown);
    }

    #[test]
    fn an_mcp_tool_names_its_server() {
        let tool = mcp_tool("mcp__github__list__issues").unwrap();
        assert_eq!((&*tool.server, &*tool.tool), ("github", "list__issues"));
        assert!(mcp_tool("mcp__github").is_none());
        assert!(mcp_tool("Bash").is_none());
    }
}
