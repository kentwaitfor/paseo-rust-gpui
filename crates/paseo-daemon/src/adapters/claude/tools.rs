//! Claude's tool calls, from the first piece of the input to the result.

use std::collections::HashMap;
use std::path::Path;

use indexmap::IndexMap;
use paseo_core::timeline::ToolCall;
use serde_json::{Value, json};

use super::details::{Call, Progress};
use super::partial_json;

pub struct Tools {
    cwd: String,
    /// Calls without a result, the oldest first.
    open: IndexMap<String, Open>,
    /// Inputs that arrive in pieces, by their place in the message.
    arriving: HashMap<u64, Arriving>,
}

struct Open {
    tool: String,
    input: Value,
    files: Vec<Value>,
}

struct Arriving {
    call: String,
    text: String,
}

/// A call's place in Claude's messages.
pub fn is_call(block: &Value) -> bool {
    matches!(
        block["type"].as_str(),
        Some("tool_use" | "server_tool_use" | "mcp_tool_use")
    )
}

pub fn is_result(block: &Value) -> bool {
    let kind = block["type"].as_str().unwrap_or_default();
    kind == "tool_result"
        || [
            "mcp_tool_result",
            "web_fetch_tool_result",
            "web_search_tool_result",
            "code_execution_tool_result",
            "bash_code_execution_tool_result",
            "text_editor_code_execution_tool_result",
            "advisor_tool_result",
        ]
        .contains(&kind)
}

impl Tools {
    pub fn new(cwd: String) -> Self {
        Self {
            cwd,
            open: IndexMap::new(),
            arriving: HashMap::new(),
        }
    }

    pub fn name(&self, call: &str) -> Option<&str> {
        self.open.get(call).map(|open| &*open.tool)
    }

    /// The input of a call that has no result yet.
    pub fn input(&self, call: &str) -> Option<&Value> {
        self.open.get(call).map(|open| &open.input)
    }

    /// Takes a call's block. Returns the call when it is new.
    pub fn called(&mut self, block: &Value) -> Option<ToolCall> {
        let id = block["id"].as_str()?;
        let name = block["name"].as_str().filter(|name| !name.is_empty());
        let input = &block["input"];
        let files = files(input, &self.cwd);
        let new = !self.open.contains_key(id);
        let open = self.open.entry(id.into()).or_insert_with(|| Open {
            tool: "tool".into(),
            input: Value::Null,
            files: vec![],
        });
        if let Some(name) = name {
            open.tool = name.into();
        }
        if input.is_object() {
            open.input = input.clone();
        }
        if !files.is_empty() {
            open.files = files;
        }
        new.then(|| open.call(id).shown(Progress::Running))
    }

    /// Notes that a block of a message begins, so that its pieces find their call.
    pub fn begins(&mut self, index: u64, block: &Value) {
        if block["type"] == "tool_use"
            && let Some(call) = block["id"].as_str()
        {
            let (call, text) = (call.into(), String::new());
            self.arriving.insert(index, Arriving { call, text });
        }
    }

    pub fn ends(&mut self, index: u64) {
        self.arriving.remove(&index);
    }

    /// Takes a piece of an input. Returns the call if more of it can be shown.
    pub fn more_input(&mut self, index: u64, piece: &str) -> Option<ToolCall> {
        let arriving = self.arriving.get_mut(&index)?;
        arriving.text.push_str(piece);
        let started = partial_json::read(&arriving.text)?;
        if !started.complete && started.members.is_empty() {
            return None;
        }
        let input = Value::Object(started.members);
        let files = files(&input, &self.cwd);
        let open = self.open.get_mut(&arriving.call)?;
        if same(&open.input, &input) {
            return None;
        }
        open.input = input;
        if !files.is_empty() {
            open.files = files;
        }
        Some(open.call(&arriving.call).shown(Progress::Running))
    }

    /// Takes a result. `result` is Claude's own form of it, or `null`.
    pub fn finished(&mut self, block: &Value, result: &Value) -> Option<ToolCall> {
        let id = block["tool_use_id"]
            .as_str()
            .filter(|id| !id.trim().is_empty())?;
        let open = self.open.shift_remove(id).unwrap_or_else(|| Open {
            tool: block["tool_name"].as_str().unwrap_or("tool").into(),
            input: Value::Null,
            files: vec![],
        });
        let advice = block["type"] == "advisor_tool_result";
        let advisor = |kind: &str| advice && block["content"]["type"] == kind;
        let content = match &block["content"] {
            _ if advisor("advisor_redacted_result") => "".into(),
            content if advisor("advisor_result") => content["text"].clone(),
            content => without_images(content),
        };
        let progress = if block["is_error"] == true || advisor("advisor_tool_result_error") {
            let mut error = block.clone();
            error["is_error"] = true.into();
            error["content"] = content;
            Progress::Failed(error)
        } else {
            let output = open.output(&text(&content));
            Progress::Completed { output, result }
        };
        Some(open.call(id).shown(progress))
    }

    /// Gives up every call that has no result.
    pub fn cancel(&mut self) -> Vec<ToolCall> {
        self.arriving.clear();
        let open = std::mem::take(&mut self.open);
        let canceled = |(id, open): (&String, &Open)| open.call(id).shown(Progress::Canceled);
        open.iter().map(canceled).collect()
    }
}

impl Open {
    fn call<'a>(&'a self, id: &'a str) -> Call<'a> {
        Call {
            id,
            tool: &self.tool,
            input: &self.input,
        }
    }

    /// The result in a form that says what the tool did, as Paseo saves it.
    fn output(&self, text: &str) -> Value {
        let tool = self.tool.to_lowercase();
        let has = |names: &[&str]| names.iter().any(|name| tool.contains(name));
        let command = &self.input["command"];
        if has(&["bash", "shell", "command"]) || command.is_string() || command.is_array() {
            let mut output = json!({
                "type": "command",
                "command": command_text(&self.input),
                "output": text,
            });
            if let Some(cwd) = self.input["cwd"].as_str() {
                output["cwd"] = cwd.into();
            }
            return output;
        }
        if let Some(path) = self.input["file_path"].as_str() {
            if has(&["write", "create_file"]) {
                let content = self.input["content"].as_str().unwrap_or(text);
                return json!({
                    "type": "file_write", "filePath": path, "oldContent": "", "newContent": content,
                });
            }
            if has(&["edit", "patch"]) || tool == "apply_diff" {
                let mut output = json!({ "type": "file_edit", "filePath": path });
                let parts = [
                    ("diff", ["patch", "diff"]),
                    ("oldContent", ["old_str", "old_string"]),
                    ("newContent", ["new_str", "new_string"]),
                ];
                for (name, from) in parts {
                    let part = from.iter().find_map(|from| self.input[*from].as_str());
                    if let Some(part) = part {
                        output[name] = part.into();
                    }
                }
                return output;
            }
            if has(&["read"]) || tool == "view_file" {
                return json!({ "type": "file_read", "filePath": path, "content": text });
            }
        }
        let mut output = json!({});
        if !text.is_empty() {
            output["output"] = serde_json::from_str(text).unwrap_or_else(|_| text.into());
        }
        if !self.files.is_empty() {
            output["files"] = self.files.clone().into();
        }
        let empty = output.as_object().is_none_or(|output| output.is_empty());
        if empty { Value::Null } else { output }
    }
}

fn command_text(input: &Value) -> String {
    let said = |text: &Value| {
        let text = text.as_str().filter(|text| !text.is_empty());
        text.map(str::to_owned)
    };
    let words = || {
        let words = input["command"].as_array()?.iter();
        let words: Vec<_> = words.filter_map(Value::as_str).collect();
        (!words.is_empty()).then(|| words.join(" "))
    };
    said(&input["command"])
        .or_else(words)
        .or_else(|| said(&input["description"]))
        .unwrap_or_else(|| "command".into())
}

/// Whether nothing new arrived. A list or an object always counts as new, as in Paseo.
fn same(known: &Value, now: &Value) -> bool {
    let (Some(known), Some(now)) = (known.as_object(), now.as_object()) else {
        return false;
    };
    let nested = |value: &Value| value.is_array() || value.is_object();
    known.len() == now.len()
        && now
            .iter()
            .all(|(name, value)| !nested(value) && known.get(name) == Some(value))
}

/// The files that an input names, relative to the agent's folder.
fn files(input: &Value, cwd: &str) -> Vec<Value> {
    let file = |path: &str| {
        let exists = Path::new(path).exists();
        let inside = Path::new(path).strip_prefix(cwd).ok();
        let short = inside
            .and_then(Path::to_str)
            .filter(|path| !path.is_empty());
        let kind = if exists { "update" } else { "add" };
        json!({ "path": short.unwrap_or(path), "kind": kind })
    };
    let named = |path: &Value| {
        let path = path.as_str().filter(|path| !path.is_empty());
        path.map(file)
    };
    if let Some(file) = named(&input["file_path"]) {
        return vec![file];
    }
    let list = input["files"].as_array().into_iter().flatten();
    list.filter_map(named).collect()
}

/// Pictures would fill the conversation with their data.
fn without_images(content: &Value) -> Value {
    let Some(blocks) = content.as_array() else {
        return content.clone();
    };
    let shown = blocks.iter().map(|block| {
        let image = block["type"] == "image" && block["source"]["type"] == "base64";
        match image {
            true => json!({ "type": "text", "text": "[image]" }),
            false => block.clone(),
        }
    });
    shown.collect::<Vec<_>>().into()
}

fn text(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.into();
    }
    let texts = content.as_array().and_then(|blocks| {
        let text = |block: &Value| match block["type"] == "text" {
            true => block["text"].as_str().map(str::to_owned),
            false => None,
        };
        blocks.iter().map(text).collect::<Option<String>>()
    });
    texts.unwrap_or_else(|| match content {
        Value::Null => String::new(),
        content => content.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use paseo_core::timeline::ToolStatus;

    use super::*;

    fn tools() -> Tools {
        Tools::new("/work".into())
    }

    fn call(name: &str, input: Value) -> Value {
        json!({ "type": "tool_use", "id": "t1", "name": name, "input": input })
    }

    #[test]
    fn a_call_grows_with_its_input_and_ends_with_its_result() {
        let mut tools = tools();
        let block = call("Bash", json!({}));
        tools.begins(1, &block);
        assert_eq!(tools.called(&block).unwrap().detail["command"], "");
        assert!(tools.more_input(1, r#"{"command":"l"#).is_none());
        let grown = tools.more_input(1, r#"s","desc"#).unwrap();
        assert_eq!(grown.detail["command"], "ls");
        assert!(tools.more_input(1, "ription").is_none());
        tools.ends(1);
        // The whole message repeats the call.
        assert!(
            tools
                .called(&call("Bash", json!({ "command": "ls" })))
                .is_none()
        );
        let result = json!({ "type": "tool_result", "tool_use_id": "t1", "content": "a.txt" });
        let done = tools.finished(&result, &Value::Null).unwrap();
        assert_eq!(done.status, ToolStatus::Completed);
        assert_eq!(done.detail["output"], "a.txt");
        assert!(tools.cancel().is_empty());
    }

    #[test]
    fn a_failure_keeps_claudes_own_words() {
        let mut tools = tools();
        tools.called(&call("Read", json!({ "file_path": "/work/a" })));
        let result = json!({
            "type": "tool_result", "tool_use_id": "t1", "is_error": true, "content": "No file",
        });
        let failed = tools.finished(&result, &Value::Null).unwrap();
        assert_eq!(failed.status, ToolStatus::Failed);
        assert_eq!(failed.error, Some(result));
        let late = json!({ "type": "tool_result", "tool_use_id": "t9", "content": "x" });
        assert_eq!(tools.finished(&late, &Value::Null).unwrap().name, "tool");
    }

    #[test]
    fn a_picture_leaves_only_a_mark() {
        let mut tools = tools();
        tools.called(&call("mcp__a__shot", json!({ "files": ["/work/b"] })));
        let picture = json!({ "type": "image", "source": { "type": "base64", "data": "AAAA" } });
        let words = json!({ "type": "text", "text": "Done " });
        let result = json!({
            "type": "tool_result", "tool_use_id": "t1", "content": [words, picture],
        });
        let done = tools.finished(&result, &Value::Null).unwrap();
        let output = json!({
            "output": "Done [image]", "files": [{ "path": "b", "kind": "add" }],
        });
        assert_eq!(done.detail["output"], output);
    }

    #[test]
    fn open_calls_are_given_up_in_order() {
        let mut tools = tools();
        for id in ["b", "a"] {
            tools.called(&json!({ "type": "tool_use", "id": id, "name": "Bash", "input": {} }));
        }
        let canceled = tools.cancel();
        let ids: Vec<_> = canceled.iter().map(|call| &*call.call_id).collect();
        assert_eq!(ids, ["b", "a"]);
        assert_eq!(canceled[0].status, ToolStatus::Canceled);
    }
}
