//! What Antigravity's tools do, in the form that a conversation shows.

use paseo_core::timeline::{Item, McpTool, Task, ToolCall, ToolStatus};
use serde_json::{Value, json};

use crate::adapters::acp::tools::{
    self as acp, Commands, fields, mcp_tool, parts, some, text, written,
};

/// Paseo's own tool server. It can also appear in a conversation that no longer has it.
const PASEO: &str = "paseo";
/// The tool that tells the agent's plan.
pub(super) const STEPS: &str = "update_steps";

/// A tool call, as far as Antigravity told.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub id: String,
    pub(super) name: Option<String>,
    title: String,
    kind: Option<String>,
    pub(super) status: String,
    pub(super) input: Value,
    output: Value,
    locations: Value,
    content: Value,
}

/// How a tool call looks to people.
struct Look {
    name: String,
    mcp: Option<McpTool>,
    detail: Value,
}

impl Tool {
    /// An update leaves out what stays.
    pub fn new(id: &str, update: &Value, before: Option<&Self>) -> Self {
        let text = |name: &str| update[name].as_str().map(str::to_owned);
        let value = |name: &str, before: Option<&Value>| {
            let value = update.get(name).or(before);
            value.cloned().unwrap_or_default()
        };
        let title = text("title").or_else(|| Some(before?.title.clone()));
        Self {
            id: id.into(),
            title: title
                .or_else(|| text("name"))
                .unwrap_or_else(|| "Tool call".into()),
            name: text("name").or_else(|| before?.name.clone()),
            kind: text("kind").or_else(|| before?.kind.clone()),
            status: text("status")
                .or_else(|| Some(before?.status.clone()))
                .unwrap_or_else(|| "pending".into()),
            input: value("rawInput", before.map(|tool| &tool.input)),
            output: value("rawOutput", before.map(|tool| &tool.output)),
            locations: value("locations", before.map(|tool| &tool.locations)),
            content: value("content", before.map(|tool| &tool.content)),
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(&*self.status, "pending" | "in_progress")
    }

    /// Notes that the turn that it belongs to is over.
    pub fn end(&mut self, well: bool) {
        self.status = if well { "completed" } else { "failed" }.into();
    }

    /// Whether the agent goes on when this ends. It also leaves programs that serve something and
    /// repeated schedules open, but does not wait for them.
    pub fn is_awaited(&self) -> bool {
        let repeats = self.input["CronExpression"].as_str();
        let repeats = repeats.is_some_and(|when| !when.trim().is_empty());
        self.input["IsDaemon"] != true && !(self.name.as_deref() == Some("schedule") && repeats)
    }

    /// Whether it belongs to an agent that this one started. Antigravity shows those only while
    /// they run, so that they would be missing later.
    pub fn is_of_another_agent(&self) -> bool {
        let Some((session, call)) = self.id.split_once(':') else {
            return false;
        };
        session.len() == 36 && uuid::Uuid::try_parse(session).is_ok() && !call.is_empty()
    }

    /// What is shown in its place, if it is no tool for people. `None` shows the tool.
    pub fn instead(&self) -> Option<Option<Item>> {
        if self.name.as_deref() != Some(STEPS) || self.status == "failed" {
            return None;
        }
        if self.is_open() {
            return Some(None);
        }
        steps(&self.input).map(|items| Some(Item::Todo { items }))
    }

    pub fn shown_status(&self) -> ToolStatus {
        match &*self.status {
            "completed" => ToolStatus::Completed,
            "failed" => ToolStatus::Failed,
            _ => ToolStatus::Running,
        }
    }

    /// What the tool said, if it failed.
    pub fn error(&self) -> Value {
        match &self.output {
            Value::Null => json!({ "message": "Tool failed" }),
            output => output.clone(),
        }
    }

    pub fn shown(&self, servers: &[String]) -> ToolCall {
        let look = self.look(servers);
        let status = self.shown_status();
        ToolCall {
            agent_message: None,
            call_id: self.id.clone(),
            name: look.name,
            mcp: look.mcp,
            status,
            error: (status == ToolStatus::Failed).then(|| self.error()),
            detail: look.detail,
            metadata: None,
        }
    }

    fn look(&self, servers: &[String]) -> Look {
        let name = self.name.as_deref().unwrap_or_default();
        let input = &self.input;
        let unknown =
            |input: &Value| json!({ "type": "unknown", "input": input, "output": self.output });
        let filled = |name: &str| input[name].as_str().filter(|text| !text.is_empty());
        if name == "call_mcp_tool"
            && let (Some(server), Some(tool)) = (filled("ServerName"), filled("ToolName"))
        {
            return Look {
                name: format!("{server}.{tool}"),
                mcp: Some(McpTool {
                    server: server.into(),
                    tool: tool.into(),
                }),
                detail: unknown(&input["Arguments"]),
            };
        }
        if name.starts_with("mcp_") {
            let mut servers = servers.to_vec();
            servers.push(PASEO.into());
            let mcp = mcp_tool(name, &servers);
            let shown = mcp.as_ref();
            let shown = shown.map(|mcp| format!("{}.{}", mcp.server, mcp.tool));
            return Look {
                name: shown.unwrap_or_else(|| name.into()),
                mcp,
                detail: unknown(&without_note(input)),
            };
        }
        Look {
            name: self.name.as_ref().unwrap_or(&self.title).clone(),
            mcp: mcp_tool(name, servers),
            detail: self.own_detail(name).unwrap_or_else(|| self.usual_detail()),
        }
    }

    /// What Antigravity's own tools tell. `None` if this is another one, or not as it should be.
    fn own_detail(&self, name: &str) -> Option<Value> {
        let input = &self.input;
        let detail = match name {
            "invoke_subagent" => {
                let names = ["Role", "TypeName", "Model", "Workspace", "Prompt"];
                let [role, kind, model, folder, prompt] = filled(texts(input, names)?);
                let known = [role, kind, model, folder, prompt];
                known.iter().any(Option::is_some).then(|| {
                    let model_note = model.map(|model| format!("({model})"));
                    let label = [role.or(kind), model_note.as_deref()];
                    let about = [
                        role.map(|role| format!("Role: {role}")),
                        kind.map(|kind| format!("Type: {kind}")),
                        model.map(|model| format!("Model: {model}")),
                        folder.map(|folder| format!("Workspace: {folder}")),
                    ];
                    let about = joined(about.iter().map(Option::as_deref), "\n");
                    let output = self.output_text();
                    let text = [about.as_deref(), prompt, output.as_deref()];
                    about_agents(joined(label, " "), joined(text, "\n\n"))
                })
            }
            "send_message" => {
                let [to, message] = filled(texts(input, ["Recipient", "Message"])?);
                (to.is_some() || message.is_some()).then(|| {
                    let label = to.map_or("Send message".into(), |to| format!("To {to}"));
                    about_agents(Some(label), message.map(Into::into))
                })
            }
            "manage_subagents" => self.managed_agents(),
            "define_subagent" => {
                let names = ["Name", "Description", "SystemPrompt"];
                let [name, description, prompt] = filled(texts(input, names)?);
                let known = [name, description, prompt];
                known.iter().any(Option::is_some).then(|| {
                    let text = joined([description, prompt], "\n\n");
                    about_agents(name.map(Into::into), text)
                })
            }
            "run_command" => input["CommandLine"].as_str().map(|command| {
                let output = &self.output;
                let code = &output["exit_code"];
                let told = output.is_object()
                    && matches!(output["output"], Value::Null | Value::String(_))
                    && (code.is_null() || code.is_number());
                let mut detail = json!({ "type": "shell", "command": command });
                if told && let Some(text) = output.get("output") {
                    detail["output"] = text.clone();
                }
                if told && let Some(code) = output.get("exit_code") {
                    detail["exitCode"] = code.clone();
                }
                detail
            }),
            "write_file" => texts(input, ["Path", "Content"]).and_then(|[path, content]| {
                let mut detail = json!({ "type": "write", "filePath": path? });
                if let Some(content) = content {
                    detail["content"] = content.into();
                }
                Some(detail)
            }),
            "search_web" => input["query"]
                .as_str()
                .map(|query| json!({ "type": "search", "toolName": "web_search", "query": query })),
            _ => None,
        };
        let is_about_agents = matches!(
            name,
            "invoke_subagent" | "send_message" | "manage_subagents" | "define_subagent"
        );
        match detail {
            None if !is_about_agents => self.read(),
            detail => detail,
        }
    }

    fn read(&self) -> Option<Value> {
        if self.kind.as_deref() != Some("read") {
            return None;
        }
        let place = self.locations[0]["path"].as_str();
        let place = place.or_else(|| self.input["Path"].as_str())?;
        let line = |name: &str| self.input[name].as_u64().filter(|line| *line > 0);
        let (first, last) = (line("StartLine"), line("EndLine"));
        let mut detail = json!({ "type": "read", "filePath": place });
        if let Some(first) = first {
            detail["offset"] = first.into();
            if let Some(last) = last.filter(|last| *last >= first) {
                detail["limit"] = (last - first + 1).into();
            }
        }
        Some(detail)
    }

    fn managed_agents(&self) -> Option<Value> {
        let output = self.output_text();
        let [action] = filled(texts(&self.input, ["Action"]).unwrap_or_default());
        let agents = self.input["ConversationIds"].as_array();
        let agents = agents.into_iter().flatten().filter_map(Value::as_str);
        let agents: Vec<_> = agents.map(str::trim).filter(|id| !id.is_empty()).collect();
        if action.is_none() && agents.is_empty() && output.is_none() {
            return None;
        }
        let count = match agents.len() {
            0 => String::new(),
            count => format!(" ({count})"),
        };
        let about = [
            action.map(|action| format!("Action: {action}")),
            (!agents.is_empty()).then(|| format!("Conversation IDs: {}", agents.join(", "))),
        ];
        let about = joined(about.iter().map(Option::as_deref), "\n");
        let text = joined([about.as_deref(), output.as_deref()], "\n\n");
        let label = action.map(|action| format!("{action}{count}"));
        Some(about_agents(label, text))
    }

    fn output_text(&self) -> Option<String> {
        let text = match &self.output {
            Value::Null => return None,
            Value::String(text) => text.trim().to_owned(),
            other => other.to_string(),
        };
        Some(text).filter(|text| !text.is_empty())
    }

    /// What the protocol says about a tool that Antigravity does not explain itself.
    fn usual_detail(&self) -> Value {
        let text = written(&self.content);
        match self.kind.as_deref() {
            Some("read" | "search" | "execute" | "fetch") => {}
            Some("edit" | "delete") => return self.edit(text),
            Some("think") => return plain(Some(&self.title), "brain", text),
            Some("switch_mode") => return plain(Some(&self.title), "sparkles", text),
            _ => {
                let name = self.name.as_deref().unwrap_or_default().to_lowercase();
                if name.contains("edit") {
                    return self.edit(text);
                }
                let only_text = self.input.is_null() && self.output.is_null();
                return match text.filter(|_| only_text) {
                    Some(text) => plain(Some(&self.title), "wrench", Some(text)),
                    None => {
                        json!({ "type": "unknown", "input": self.input, "output": self.output })
                    }
                };
            }
        }
        let update = json!({
            "title": self.title, "kind": self.kind, "rawInput": self.input, "rawOutput": self.output,
            "locations": self.locations, "content": self.content,
        });
        let tool = acp::Tool::new(&self.id, &update, None, &[]);
        let mut detail = tool.detail(&Commands::new());
        if let Some(detail) = detail.as_object_mut() {
            let no_paths = |paths: &Value| paths.as_array().is_some_and(Vec::is_empty);
            if detail.get("filePaths").is_some_and(no_paths) {
                detail.remove("filePaths");
            }
        }
        detail
    }

    fn edit(&self, written: Option<String>) -> Value {
        let input = &self.input;
        let change = parts(&self.content).find(|part| part["type"] == "diff");
        let change = change.unwrap_or(&Value::Null);
        let place = text(change, &["path"])
            .or_else(|| text(input, &["filePath", "path", "file"]))
            .or_else(|| self.locations[0]["path"].as_str());
        // Also spaces and nothing at all can be the change.
        let whole = |names: &[&str]| names.iter().find_map(|name| input[*name].as_str());
        let is_delete = self.kind.as_deref() == Some("delete");
        let old: &[&str] = match is_delete {
            true => &["oldText"],
            false => &["oldString", "oldText"],
        };
        let new = match is_delete {
            true => Some(""),
            false => change["newText"]
                .as_str()
                .or_else(|| whole(&["newString", "newText"])),
        };
        let own = text(input, &["unifiedDiff"]).filter(|_| !is_delete);
        fields([
            ("type", Some("edit".into())),
            ("filePath", Some(place.unwrap_or_default().into())),
            (
                "oldString",
                some(change["oldText"].as_str().or_else(|| whole(old))),
            ),
            ("newString", some(new)),
            ("unifiedDiff", some(own.or(written.as_deref()))),
        ])
    }
}

/// The steps of a plan. `None` if they are not as they should be.
pub(super) fn steps(input: &Value) -> Option<Vec<Task>> {
    let mut seen: Vec<&str> = vec![];
    let mut tasks = vec![];
    for step in input["steps"].as_array()? {
        let title = step["title"].as_str()?.trim();
        let (status, note) = match step["status"].as_str()? {
            "done" | "completed" => ("completed", ""),
            "skipped" => ("completed", " (skipped)"),
            "in_progress" => ("in_progress", ""),
            "pending" => ("pending", ""),
            "failed" => ("pending", " (failed)"),
            _ => return None,
        };
        if title.is_empty() {
            continue;
        }
        seen.push(title);
        let count = seen.iter().filter(|known| **known == title).count();
        tasks.push(Task {
            id: Some(json!([title, count]).to_string()),
            text: format!("{title}{note}"),
            status: Some(status.into()),
            completed: status == "completed",
            active_form: None,
        });
    }
    Some(tasks)
}

/// Antigravity notes for itself why it calls a tool of a server.
fn without_note(input: &Value) -> Value {
    let mut input = input.clone();
    if let Some(input) = input.as_object_mut() {
        input.remove("toolSummary");
    }
    input
}

/// The role, the kind and the task of the helper that `invoke_subagent` starts.
pub(super) fn invoked(input: &Value) -> [Option<String>; 3] {
    // One that is not a text makes the others doubtful, too.
    let names = ["Role", "TypeName", "Prompt", "Model", "Workspace"];
    let [role, kind, prompt, ..] = filled(texts(input, names).unwrap_or_default());
    [role, kind, prompt].map(|text| text.map(Into::into))
}

/// Who gets the message of `send_message`.
pub(super) fn recipient(input: &Value) -> Option<&str> {
    let [to, _] = filled(texts(input, ["Recipient", "Message"])?);
    to
}

/// What `manage_subagents` does, and with which helpers. `None` if it does not say.
pub(super) fn managed(input: &Value) -> Option<(Option<&str>, Vec<&str>)> {
    let [action] = filled(texts(input, ["Action"])?);
    let helpers = match input.get("ConversationIds") {
        None => vec![],
        Some(ids) => {
            let ids = ids.as_array()?.iter().map(Value::as_str);
            ids.collect::<Option<Vec<_>>>()?
        }
    };
    let helpers = helpers.into_iter().map(str::trim);
    let helpers: Vec<_> = helpers.filter(|id| !id.is_empty()).collect();
    (action.is_some() || !helpers.is_empty()).then_some((action, helpers))
}

/// How a tool looks that a helper called, by what Antigravity wrote down about it. `output` is
/// `None` while the tool runs, or if it gave nothing.
pub(super) fn written_down(name: &str, input: &Value, output: Option<&str>) -> Value {
    let detail = match name {
        "invoke_subagent" | "send_message" | "manage_subagents" | "define_subagent" => {
            let update = json!({ "name": name, "rawInput": input, "rawOutput": output });
            Tool::new("", &update, None).own_detail(name)
        }
        "run_command" => input["CommandLine"].as_str().map(|command| {
            let (code, output) = command_output(output);
            fields([
                ("type", Some("shell".into())),
                ("command", Some(command.into())),
                ("output", some(output)),
                ("exitCode", code.map(Into::into)),
            ])
        }),
        "read_file" => read_file(input, output),
        "edit_file" => edit_file(input),
        "write_file" => texts(input, ["Path", "Content"]).and_then(|[path, content]| {
            Some(fields([
                ("type", Some("write".into())),
                ("filePath", Some(path?.into())),
                ("content", some(content)),
            ]))
        }),
        "search_web" => input["query"].as_str().map(|query| {
            fields([
                ("type", Some("search".into())),
                ("toolName", Some("web_search".into())),
                ("query", Some(query.into())),
                ("content", some(output)),
            ])
        }),
        _ => None,
    };
    detail.unwrap_or_else(|| {
        let input = match name.starts_with("mcp_") {
            true => without_note(input),
            false => input.clone(),
        };
        json!({ "type": "unknown", "input": input, "output": output })
    })
}

/// How a command ended and what it printed.
fn command_output(text: Option<&str>) -> (Option<i64>, Option<&str>) {
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return (None, None);
    };
    let ended = || {
        let (code, rest) = text
            .strip_prefix("Command exited with code ")?
            .split_once('.')?;
        let rest = match rest
            .strip_prefix("\r\n")
            .or_else(|| rest.strip_prefix('\n'))
        {
            Some(rest) => rest,
            None => Some(rest).filter(|rest| rest.is_empty())?,
        };
        Some((code.parse().ok()?, rest))
    };
    let ended = ended();
    let code = ended.map(|(code, _)| code);
    let after_title = text
        .match_indices("\nCommand output:")
        .find_map(|(at, title)| {
            let rest = &text[at + title.len()..];
            rest.strip_prefix("\r\n")
                .or_else(|| rest.strip_prefix('\n'))
        });
    let output = after_title.or_else(|| match ended {
        Some((_, rest)) => {
            Some(rest.trim()).filter(|rest| !matches!(*rest, "" | "No output from the command."))
        }
        None => Some(text),
    });
    (code, output)
}

fn read_file(input: &Value, output: Option<&str>) -> Option<Value> {
    let [path] = texts(input, ["Path"])?;
    let path = path.filter(|path| !path.is_empty())?;
    let line = |name: &str| match input.get(name) {
        None => Some(None),
        Some(line) => line.as_u64().filter(|line| *line > 0).map(Some),
    };
    let (first, last) = (line("StartLine")?, line("EndLine")?);
    let count = first.zip(last).filter(|(first, last)| last >= first);
    Some(fields([
        ("type", Some("read".into())),
        ("filePath", Some(path.into())),
        ("offset", first.map(Into::into)),
        (
            "limit",
            count.map(|(first, last)| (last - first + 1).into()),
        ),
        ("content", some(output)),
    ]))
}

fn edit_file(input: &Value) -> Option<Value> {
    let [path, old, new] = texts(input, ["Path", "Target", "Replacement"])?;
    let path = path.filter(|path| !path.is_empty())?;
    let changes = match input.get("Edits") {
        None => vec![],
        Some(changes) => {
            let changes = changes.as_array()?.iter();
            let changes = changes.map(|change| texts(change, ["Target", "Replacement"]));
            changes.collect::<Option<Vec<_>>>()?
        }
    };
    let [first_old, first_new] = changes.first().copied().unwrap_or_default();
    Some(fields([
        ("type", Some("edit".into())),
        ("filePath", Some(path.into())),
        ("oldString", some(old.or(first_old))),
        ("newString", some(new.or(first_new))),
    ]))
}

/// These fields, if every one that is there is a text.
fn texts<'a, const N: usize>(input: &'a Value, names: [&str; N]) -> Option<[Option<&'a str>; N]> {
    let input = input.as_object()?;
    let mut found = [None; N];
    for (found, name) in found.iter_mut().zip(names) {
        if let Some(value) = input.get(name) {
            *found = Some(value.as_str()?);
        }
    }
    Some(found)
}

fn filled<const N: usize>(texts: [Option<&str>; N]) -> [Option<&str>; N] {
    texts.map(|text| text.map(str::trim).filter(|text| !text.is_empty()))
}

fn joined<'a>(parts: impl IntoIterator<Item = Option<&'a str>>, between: &str) -> Option<String> {
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(between))
}

fn about_agents(label: Option<String>, text: Option<String>) -> Value {
    plain(label.as_deref(), "bot", text)
}

fn plain(label: Option<&str>, icon: &str, text: Option<String>) -> Value {
    let mut detail = json!({ "type": "plain_text", "icon": icon });
    if let Some(label) = label {
        detail["label"] = label.into();
    }
    if let Some(text) = text {
        detail["text"] = text.into();
    }
    detail
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, input: Value) -> Tool {
        let update = json!({ "name": name, "title": "T", "rawInput": input });
        Tool::new("t", &update, None)
    }

    #[test]
    fn tools_of_a_server_go_by_its_name() {
        let wrapped = json!({ "ServerName": "s", "ToolName": "t", "Arguments": { "a": 1 } });
        let shown = tool("call_mcp_tool", wrapped).shown(&[]);
        assert_eq!(shown.name, "s.t");
        let want = json!({ "type": "unknown", "input": { "a": 1 }, "output": null });
        assert_eq!(shown.detail, want);
        let own = json!({ "a": 1, "toolSummary": "x" });
        let shown = tool("mcp_paseo_list_agents", own).shown(&[]);
        assert_eq!(shown.name, "paseo.list_agents");
        assert_eq!(shown.detail["input"], json!({ "a": 1 }));
        let unknown = tool("mcp_other_x", Value::Null).shown(&[]);
        assert_eq!((&*unknown.name, unknown.mcp), ("mcp_other_x", None));
    }

    #[test]
    fn a_plan_stands_in_for_its_tool() {
        let step = |title: &str, status: &str| json!({ "title": title, "status": status });
        let steps = [step("a", "done"), step("a", "skipped"), step("b", "failed")];
        let mut plan = tool(STEPS, json!({ "steps": steps }));
        assert_eq!(plan.instead(), Some(None));
        plan.end(true);
        let Some(Some(Item::Todo { items })) = plan.instead() else {
            panic!("no plan")
        };
        let items: Vec<_> = items.iter().map(|t| (&*t.text, t.completed)).collect();
        let want = [("a", true), ("a (skipped)", true), ("b (failed)", false)];
        assert_eq!(items, want);
        plan.end(false);
        assert_eq!(plan.instead(), None);
        let mut other = tool(STEPS, json!({ "steps": [step("a", "?")] }));
        other.end(true);
        assert_eq!(other.instead(), None);
    }

    #[test]
    fn a_turn_does_not_wait_for_what_runs_for_good() {
        assert!(tool("run_command", json!({ "CommandLine": "x" })).is_awaited());
        assert!(!tool("run_command", json!({ "IsDaemon": true })).is_awaited());
        assert!(!tool("schedule", json!({ "CronExpression": "* *" })).is_awaited());
        assert!(tool("schedule", json!({ "CronExpression": " " })).is_awaited());
        assert!(tool("other", json!({ "CronExpression": "* *" })).is_awaited());
    }

    #[test]
    fn a_tool_of_another_agent_is_known_by_its_id() {
        let of = |id: &str| Tool::new(id, &json!({}), None).is_of_another_agent();
        assert!(of("0a0b0c0d-0000-4000-8000-00000000000f:call_1"));
        assert!(!of("0a0b0c0d-0000-4000-8000-00000000000f:"));
        assert!(!of("call_1") && !of("x:call_1"));
    }

    #[test]
    fn a_failure_shows_what_the_tool_said() {
        let mut failed = tool("run_command", json!({ "CommandLine": "x" }));
        failed.end(false);
        let message = json!({ "message": "Tool failed" });
        assert_eq!(failed.shown(&[]).error, Some(message));
        let update = json!({ "status": "failed", "rawOutput": { "error": "nope" } });
        let failed = Tool::new("t", &update, Some(&failed));
        assert_eq!(failed.shown(&[]).error, Some(json!({ "error": "nope" })));
        let want = json!({ "type": "shell", "command": "x" });
        assert_eq!(failed.shown(&[]).detail, want);
    }

    #[test]
    fn what_was_written_down_looks_like_the_tool_itself() {
        let detail = |name, input, output| written_down(name, &input, output);
        let ls = json!({ "CommandLine": "ls" });
        let shell = |output| {
            let mut shell = detail("run_command", ls.clone(), Some(output));
            (shell["output"].take(), shell["exitCode"].as_i64())
        };
        let whole = "Command exited with code -2.\n\nCommand output:\na\nb";
        assert_eq!(shell(whole), ("a\nb".into(), Some(-2)));
        let silent = "Command exited with code 0.\nNo output from the command.";
        assert_eq!(shell(silent), (Value::Null, Some(0)));
        let other = "Command exited with code 0. Well";
        assert_eq!(shell(other), (other.into(), None));
        let file = json!({ "Path": "/f", "StartLine": 3, "EndLine": 5 });
        let read =
            json!({ "type": "read", "filePath": "/f", "offset": 3, "limit": 3, "content": "x" });
        assert_eq!(detail("read_file", file, Some("x")), read);
        let changes = json!({ "Path": "/f", "Edits": [{ "Target": "a", "Replacement": "b" }] });
        let edit = json!({ "type": "edit", "filePath": "/f", "oldString": "a", "newString": "b" });
        assert_eq!(detail("edit_file", changes, None), edit);
        let odd = json!({ "Path": "/f", "StartLine": 0 });
        let unknown = json!({ "type": "unknown", "input": odd, "output": null });
        assert_eq!(detail("read_file", odd, None), unknown);
        let noted = json!({ "a": 1, "toolSummary": "why" });
        let plain = json!({ "type": "unknown", "input": { "a": 1 }, "output": "x" });
        assert_eq!(detail("mcp_s_t", noted, Some("x")), plain);
    }

    #[test]
    fn calls_about_helpers_need_the_right_types() {
        let all = json!({ "Role": " R ", "TypeName": "", "Prompt": "P" });
        let [role, kind, prompt] = invoked(&all);
        assert_eq!(
            (role, kind, prompt),
            (Some("R".into()), None, Some("P".into()))
        );
        assert_eq!(
            invoked(&json!({ "Role": "R", "Model": 1 })),
            [None, None, None]
        );
        assert_eq!(managed(&json!({ "ConversationIds": [1] })), None);
        assert_eq!(managed(&json!({ "ConversationIds": [" "] })), None);
        let kill = json!({ "Action": "kill", "ConversationIds": [" a "] });
        assert_eq!(managed(&kill), Some((Some("kill"), vec!["a"])));
    }
}
