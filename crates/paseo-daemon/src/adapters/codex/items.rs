//! Codex's commands, file changes and other tools, in the form that a conversation shows.

use paseo_core::timeline::{McpTool, ToolCall, ToolStatus};
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// Longer changes are cut in the conversation.
const DIFF_LIMIT: usize = 12_000;

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Tool {
    CommandExecution(Command),
    FileChange {
        #[serde(default)]
        changes: Vec<Change>,
    },
    McpToolCall {
        server: Option<String>,
        tool: String,
        #[serde(default)]
        arguments: Value,
        #[serde(default)]
        result: Value,
    },
    WebSearch(Search),
    CollabAgentToolCall {
        prompt: Option<String>,
        #[serde(default)]
        tool: String,
        #[serde(default)]
        agents_states: Map<String, Value>,
    },
    SubAgentActivity {
        kind: Activity,
        agent_path: String,
    },
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Activity {
    Started,
    Interacted,
    Interrupted,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Command {
    command: String,
    cwd: Option<String>,
    aggregated_output: Option<String>,
    exit_code: Option<i64>,
}

#[derive(Deserialize)]
struct Search {
    query: Option<String>,
    results: Option<Vec<Value>>,
}

#[derive(Deserialize)]
struct Change {
    path: String,
    #[serde(default)]
    kind: Kind,
    #[serde(default)]
    diff: String,
}

#[derive(Default, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Kind {
    Add,
    Delete,
    Update {
        move_path: Option<String>,
    },
    #[default]
    #[serde(other)]
    Other,
}

/// `None` if the item is not a tool call that this daemon shows.
pub fn tool_call(item: &Value, cwd: &str) -> Option<ToolCall> {
    let id = item["id"].as_str().filter(|id| !id.is_empty())?;
    let error = item.get("error").filter(|error| !error.is_null()).cloned();
    let tool = Tool::deserialize(item).ok()?;
    let said = item["status"].as_str();
    let status = match (&error, &tool, said) {
        (_, Tool::SubAgentActivity { kind, .. }, _) => match kind {
            Activity::Interrupted => ToolStatus::Canceled,
            _ => ToolStatus::Running,
        },
        (Some(_), ..) => ToolStatus::Failed,
        // Codex reports a search only once it is over.
        (None, Tool::WebSearch(_), None) => ToolStatus::Completed,
        (
            None,
            Tool::CollabAgentToolCall {
                tool,
                agents_states,
                ..
            },
            said,
        ) => helpers_status(status(said.unwrap_or_default()), tool, agents_states),
        (None, _, said) => status(said.unwrap_or_default()),
    };
    let mut mcp = None;
    let mut failure = "Tool call failed".to_owned();
    let (name, detail) = match tool {
        Tool::CommandExecution(command) => {
            if let Some(code) = command.exit_code.filter(|code| *code >= 0) {
                failure = format!("Command exited with code {code}");
            }
            ("shell".into(), command.detail())
        }
        Tool::FileChange { changes } => ("apply_patch".into(), edit(changes, cwd)),
        Tool::McpToolCall {
            server,
            tool,
            arguments,
            result,
        } => {
            let server = server.unwrap_or_default().trim().to_owned();
            let tool = tool.trim().to_owned();
            let output = without_images(result);
            let detail = json!({ "type": "unknown", "input": arguments, "output": output });
            let name = match (server.is_empty(), tool.is_empty()) {
                (_, true) => return None,
                (true, false) => tool,
                (false, false) => {
                    let name = format!("{server}.{tool}");
                    mcp = Some(McpTool { server, tool });
                    name
                }
            };
            (name, detail)
        }
        Tool::WebSearch(search) => ("web_search".into(), search.detail()),
        Tool::CollabAgentToolCall { prompt, .. } => {
            failure = HELPER_FAILED.into();
            let prompt = prompt.filter(|prompt| !prompt.is_empty());
            (HELPER.into(), helper(HELPER, prompt))
        }
        Tool::SubAgentActivity { agent_path, .. } => {
            let name = helper_name(&agent_path);
            (HELPER.into(), helper(&spoken(name), Some(name.into())))
        }
    };
    let failed = status == ToolStatus::Failed;
    Some(ToolCall {
        call_id: id.into(),
        agent_message: None,
        name,
        mcp,
        status,
        error: failed.then(|| error.unwrap_or_else(|| json!({ "message": failure }))),
        detail,
        metadata: None,
    })
}

const HELPER: &str = "Sub-agent";
const HELPER_FAILED: &str = "Sub-agent failed";

/// Why a helper failed, if Codex does not say it.
pub fn helper_failed() -> Value {
    json!({ "message": HELPER_FAILED })
}

/// Notes how a helper's work went.
pub fn settle_helper(card: &mut ToolCall, status: ToolStatus) {
    card.status = status;
    card.error = (status == ToolStatus::Failed).then(helper_failed);
}

fn helper(kind: &str, description: Option<String>) -> Value {
    let mut detail = json!({ "type": "sub_agent", "subAgentType": kind });
    if let Some(description) = description {
        detail["description"] = description.into();
    }
    detail["log"] = "".into();
    detail["actions"] = json!([]);
    detail
}

/// A helper's name in the path that Codex gives it, such as `/root/fix_tests`.
fn helper_name(path: &str) -> &str {
    if path == "/root" {
        return "";
    }
    let inside = path.strip_prefix("/root/");
    inside.unwrap_or_else(|| path.rsplit(['/', '\\']).next().unwrap_or_default())
}

/// `fix_tests/first-one` as `Fix tests / First one`.
fn spoken(name: &str) -> String {
    let parts = name.split('/').map(|part| {
        let words = part.split(['_', '-']).filter(|word| !word.is_empty());
        let words = words.collect::<Vec<_>>().join(" ");
        let mut letters = words.trim().chars();
        let first = letters.next().map(char::to_uppercase);
        first.into_iter().flatten().chain(letters).collect()
    });
    let parts: Vec<String> = parts.filter(|part: &String| !part.is_empty()).collect();
    if parts.is_empty() {
        return HELPER.into();
    }
    parts.join(" / ")
}

/// How a call went that is about helpers, by how they are.
fn helpers_status(call: ToolStatus, tool: &str, states: &Map<String, Value>) -> ToolStatus {
    // A message that was sent says nothing about the work that it asks for.
    if call == ToolStatus::Failed || tool == "sendInput" {
        return call;
    }
    let states = states.values().filter_map(|state| state["status"].as_str());
    let states = states.filter(|state| !state.trim().is_empty());
    let states: Vec<_> = states.map(|state| helper_status(state, tool)).collect();
    if states.is_empty() {
        call
    } else if states.contains(&ToolStatus::Failed) {
        ToolStatus::Failed
    } else if states.contains(&ToolStatus::Canceled) {
        ToolStatus::Canceled
    } else if states.contains(&ToolStatus::Running) {
        ToolStatus::Running
    } else {
        ToolStatus::Completed
    }
}

/// How a helper is, in the answer to one of the agent's calls. Only `wait` and `closeAgent` tell
/// its last error. After any other call it may still go on.
pub fn helper_status(said: &str, tool: &str) -> ToolStatus {
    match said.trim().to_lowercase().as_str() {
        "error" | "errored" if ["wait", "closeAgent"].contains(&tool) => ToolStatus::Failed,
        "running" | "pendinginit" if tool == "closeAgent" => ToolStatus::Canceled,
        "error" | "errored" | "running" | "pendinginit" => ToolStatus::Running,
        "shutdown" => ToolStatus::Canceled,
        "notfound" => ToolStatus::Failed,
        _ => status(said),
    }
}

fn status(said: &str) -> ToolStatus {
    match said.trim().to_lowercase().as_str() {
        "failed" | "failure" | "error" | "errored" | "rejected" | "denied" | "declined" => {
            ToolStatus::Failed
        }
        "canceled" | "cancelled" | "interrupted" | "aborted" => ToolStatus::Canceled,
        "completed" | "complete" | "done" | "success" | "succeeded" => ToolStatus::Completed,
        _ => ToolStatus::Running,
    }
}

/// A command before it runs.
pub fn command_detail(command: &str, cwd: Option<&str>) -> Value {
    let command = Command {
        command: command.into(),
        cwd: cwd.map(str::to_owned),
        aggregated_output: None,
        exit_code: None,
    };
    command.detail()
}

impl Command {
    fn detail(self) -> Value {
        let mut detail = Map::new();
        let mut set = |name: &str, value: Value| drop(detail.insert(name.into(), value));
        set("type", "shell".into());
        set("command", without_shell(&self.command).into());
        if let Some(cwd) = self.cwd {
            set("cwd", cwd.into());
        }
        let output = self.aggregated_output.as_deref().map(without_envelope);
        if let Some(output) = output.filter(|output| !output.is_empty()) {
            set("output", output.into());
        }
        if let Some(code) = self.exit_code {
            set("exitCode", code.into());
        }
        Value::Object(detail)
    }
}

/// Codex runs each command through a shell, such as `/bin/zsh -lc 'ls'`. People asked for `ls`.
fn without_shell(command: &str) -> &str {
    let command = command.trim();
    let inner = || {
        let (shell, rest) = command.split_once(char::is_whitespace)?;
        let (option, inner) = rest.trim_start().split_once(char::is_whitespace)?;
        let name = shell.rsplit('/').next()?;
        let path = shell.len() == name.len() || shell.starts_with('/');
        let runs = path && ["zsh", "bash", "sh"].contains(&name) && ["-lc", "-c"].contains(&option);
        runs.then(|| inner.trim())
    };
    let Some(inner) = inner() else {
        return command;
    };
    let unquoted = |quote: char| inner.strip_prefix(quote)?.strip_suffix(quote);
    unquoted('\'').or_else(|| unquoted('"')).unwrap_or(inner)
}

/// Some versions put facts about the run before what the command wrote.
fn without_envelope(output: &str) -> String {
    let text = output.replace("\r\n", "\n");
    let lines: Vec<_> = text.split('\n').collect();
    let has = |start: &str| {
        let mut head = lines.iter().take(8);
        head.any(|line| line.trim().to_lowercase().starts_with(start))
    };
    let first = lines[0].trim().to_lowercase();
    let wrapped =
        first.starts_with("chunk id:") && has("wall time:") && has("process exited with code");
    if !wrapped {
        return output.to_owned();
    }
    let start = match lines.iter().position(|line| line.trim() == "Output:") {
        Some(label) => label + 1,
        None => {
            let fact = |line: &&str| {
                let line = line.trim().to_lowercase();
                let facts = [
                    "chunk id:",
                    "wall time:",
                    "process exited with code",
                    "original token count:",
                ];
                facts.iter().any(|fact| line.starts_with(fact))
            };
            lines.iter().take_while(|line| fact(line)).count()
        }
    };
    lines[start..].join("\n")
}

impl Search {
    fn detail(self) -> Value {
        let mut found: Vec<Value> = vec![];
        for result in self.results.iter().flatten() {
            let Some(url) = result["url"].as_str() else {
                continue;
            };
            let web = url.starts_with("https://") || url.starts_with("http://");
            if !web || found.iter().any(|known| known["url"] == url) {
                continue;
            }
            let title = result["title"].as_str().unwrap_or_default().trim();
            let title = if title.is_empty() { url } else { title };
            found.push(json!({ "title": title, "url": url }));
        }
        let query = self.query.unwrap_or_default();
        let mut detail = json!({ "type": "search", "query": query, "toolName": "web_search" });
        if !found.is_empty() {
            detail["webResults"] = found.into();
        }
        detail
    }
}

/// Pictures would make every saved conversation huge.
fn without_images(mut result: Value) -> Value {
    let blocks = result.get_mut("content").and_then(Value::as_array_mut);
    for block in blocks.into_iter().flatten() {
        if block["type"] == "image" && block["data"].is_string() {
            *block = json!({ "type": "text", "text": "[image]" });
        }
    }
    result
}

/// What a change shows: a difference, or the whole text of a new file.
enum Text {
    Diff(String),
    Whole(String),
    Nothing,
}

fn edit(mut changes: Vec<Change>, cwd: &str) -> Value {
    for change in &mut changes {
        change.path = inside(cwd, &change.path);
        if let Kind::Update {
            move_path: Some(path),
        } = &mut change.kind
        {
            *path = inside(cwd, path);
        }
    }
    let shown = match changes.as_slice() {
        [] => None,
        [change] => Some((change.path.clone(), change.text())),
        several => {
            let (path, diff) = preview(several);
            Some((path, Text::Diff(diff)))
        }
    };
    match shown {
        Some((path, Text::Diff(diff))) if !diff.trim().is_empty() => {
            json!({ "type": "edit", "filePath": path, "unifiedDiff": diff })
        }
        Some((path, Text::Whole(text))) if !text.trim().is_empty() => {
            json!({ "type": "edit", "filePath": path, "newString": text })
        }
        None => json!({ "type": "unknown", "input": null, "output": null }),
        Some(_) => {
            let files = changes.iter().map(|change| {
                let mut file = json!({ "path": change.path });
                if let Some(kind) = change.kind.name() {
                    file["kind"] = kind.into();
                }
                file
            });
            let files = json!({ "files": files.collect::<Vec<_>>() });
            json!({ "type": "unknown", "input": files, "output": files })
        }
    }
}

fn inside(cwd: &str, path: &str) -> String {
    let (cwd, path) = (cwd.trim_end_matches('/'), path.trim());
    let rest = path.strip_prefix(cwd).filter(|_| !cwd.is_empty());
    match rest {
        Some("") => ".".into(),
        Some(rest) => rest.strip_prefix('/').unwrap_or(path).into(),
        None => path.into(),
    }
}

impl Kind {
    fn name(&self) -> Option<&'static str> {
        match self {
            Self::Add => Some("add"),
            Self::Delete => Some("delete"),
            Self::Update { .. } => Some("update"),
            Self::Other => None,
        }
    }
}

impl Change {
    fn text(&self) -> Text {
        let start = self.diff.trim_start();
        let diff = ["diff --git", "@@", "--- ", "+++ "];
        if diff.iter().any(|mark| start.starts_with(mark)) {
            return Text::Diff(cut(&self.diff));
        }
        if matches!(self.kind, Kind::Delete) {
            return Text::Diff(cut(&self.deletion()));
        }
        if self.diff.is_empty() {
            return Text::Nothing;
        }
        Text::Whole(self.diff.clone())
    }

    fn deletion(&self) -> String {
        let path = &self.path;
        let mut lines = vec![
            format!("diff --git a/{path} b/{path}"),
            format!("--- a/{path}"),
            "+++ /dev/null".into(),
        ];
        let gone: Vec<_> = self.diff.lines().collect();
        if !gone.is_empty() {
            lines.push(format!("@@ -1,{} +0,0 @@", gone.len()));
            lines.extend(gone.iter().map(|line| format!("-{line}")));
        }
        lines.join("\n")
    }

    /// The change with a header that names the file, for a preview of several files.
    fn labeled(&self) -> String {
        let path = &self.path;
        let moved = match &self.kind {
            Kind::Update { move_path } => move_path.as_ref(),
            _ => None,
        };
        let added = matches!(self.kind, Kind::Add);
        // Codex says so in words when a file only moved.
        let only_moved = moved.is_some() && self.diff.starts_with("\n\nMoved to: ");
        let text = if only_moved {
            Text::Nothing
        } else {
            self.text()
        };
        let to = moved.unwrap_or(path);
        let header = format!("diff --git a/{path} b/{to}");
        let left = if added {
            "/dev/null".into()
        } else {
            format!("a/{path}")
        };
        let labels = format!("{header}\n--- {left}\n+++ b/{to}");
        match text {
            Text::Diff(diff) => {
                let diff = diff.strip_suffix('\n').unwrap_or(&diff);
                if diff.starts_with("diff --git") {
                    diff.into()
                } else if diff.starts_with("--- ") {
                    format!("{header}\n{diff}")
                } else {
                    format!("{labels}\n{diff}")
                }
            }
            Text::Whole(text) => {
                let lines: Vec<_> = text.lines().map(|line| format!("+{line}")).collect();
                let count = lines.len();
                format!("{labels}\n@@ -0,0 +1,{count} @@\n{}", lines.join("\n"))
            }
            Text::Nothing if added => labels,
            Text::Nothing if moved.is_some() => {
                format!("{header}\nrename from {path}\nrename to {to}")
            }
            Text::Nothing => String::new(),
        }
    }
}

fn length(text: &str) -> usize {
    text.chars().count()
}

fn start(text: &str, length: usize) -> &str {
    match text.char_indices().nth(length) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

fn cut(diff: &str) -> String {
    match length(diff).checked_sub(DIFF_LIMIT) {
        None | Some(0) => diff.into(),
        Some(rest) => {
            let kept = start(diff, DIFF_LIMIT);
            format!("{kept}\n...[truncated {rest} chars]")
        }
    }
}

/// One text for several files, with the first file's name. If it is too long, every file keeps its
/// header and an equal part of its change, and files that do not fit are counted.
fn preview(changes: &[Change]) -> (String, String) {
    const MARK: &str = "\n...[truncated]";
    const EXCERPT: usize = 80;
    let diffs = changes
        .iter()
        .map(|change| (&change.path, change.labeled()));
    let diffs: Vec<_> = diffs.filter(|(_, diff)| !diff.is_empty()).collect();
    let first = diffs.first().map_or(&changes[0].path, |(path, _)| path);
    let whole: Vec<_> = diffs.iter().map(|(_, diff)| diff.as_str()).collect();
    let combined = whole.join("\n\n");
    if length(&combined) <= DIFF_LIMIT {
        return (first.clone(), combined);
    }
    let omitted = |count: usize| match count {
        0 => String::new(),
        count => format!("\n\n...[{count} more files omitted]"),
    };
    let parts = whole.iter().map(|diff| {
        let hunk = diff.find("\n@@").map(|at| at + 1);
        let end = hunk.and_then(|hunk| Some(hunk + diff[hunk..].find('\n')? + 1));
        diff.split_at(end.unwrap_or(diff.len()))
    });
    let parts: Vec<_> = parts.collect();
    let (mut size, mut fit) = (0, 0);
    for (header, body) in &parts {
        let least = length(header) + length(body).min(EXCERPT).max(MARK.len());
        let next = size + least + if fit > 0 { 2 } else { 0 };
        if next + omitted(parts.len() - fit - 1).len() > DIFF_LIMIT {
            break;
        }
        (size, fit) = (next, fit + 1);
    }
    let rest = omitted(parts.len() - fit);
    let headers: usize = parts[..fit].iter().map(|(header, _)| length(header)).sum();
    let taken = headers + fit.saturating_sub(1) * 2 + rest.len();
    let share = DIFF_LIMIT.saturating_sub(taken) / fit.max(1);
    let shown = parts[..fit].iter().map(|(header, body)| {
        if length(body) <= share {
            format!("{header}{body}")
        } else {
            let kept = start(body, share.saturating_sub(MARK.len()));
            format!("{header}{kept}{MARK}")
        }
    });
    let shown = shown.collect::<Vec<_>>().join("\n\n");
    (first.clone(), format!("{shown}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail(item: Value) -> Value {
        tool_call(&item, "/work").unwrap().detail
    }

    fn change(path: &str, kind: Value, diff: &str) -> Value {
        json!({ "path": path, "kind": kind, "diff": diff })
    }

    fn changes(changes: Value) -> Value {
        json!({ "type": "fileChange", "id": "c", "status": "completed", "changes": changes })
    }

    #[test]
    fn a_command_is_shown_without_its_shell() {
        for (sent, shown) in [
            ("/bin/zsh -lc 'echo asked'", "echo asked"),
            ("bash -c \"ls -l\"", "ls -l"),
            ("sh -c ls", "ls"),
            ("git status", "git status"),
            ("./sh -c ls", "./sh -c ls"),
        ] {
            assert_eq!(without_shell(sent), shown);
        }
    }

    #[test]
    fn a_failed_command_says_how_it_ended() {
        let mut item = json!({
            "type": "commandExecution", "id": "c", "command": "exit 3", "cwd": "/work",
            "status": "failed", "aggregatedOutput": "", "exitCode": 3,
        });
        let call = tool_call(&item, "/work").unwrap();
        assert_eq!(call.status, ToolStatus::Failed);
        let error = json!({ "message": "Command exited with code 3" });
        assert_eq!(call.error, Some(error));
        let detail = json!({ "type": "shell", "command": "exit 3", "cwd": "/work", "exitCode": 3 });
        assert_eq!(call.detail, detail);

        item["exitCode"] = Value::Null;
        item["status"] = "declined".into();
        let declined = tool_call(&item, "/work").unwrap();
        assert_eq!(
            declined.error,
            Some(json!({ "message": "Tool call failed" }))
        );
    }

    #[test]
    fn facts_about_the_run_are_not_output() {
        let wrapped = "Chunk ID: a\nWall time: 0.1 seconds\nProcess exited with code 0\n\
                       Original token count: 2\nOutput:\nhello\n";
        assert_eq!(without_envelope(wrapped), "hello\n");
        assert_eq!(without_envelope("Wall time: 1\nx"), "Wall time: 1\nx");
    }

    #[test]
    fn one_changed_file_shows_its_difference_or_its_text() {
        let diff = "@@ -1 +1 @@\n-a\n+b\n";
        let update = json!({ "type": "update", "move_path": null });
        assert_eq!(
            detail(changes(json!([change("/work/src/a", update, diff)]))),
            json!({ "type": "edit", "filePath": "src/a", "unifiedDiff": diff })
        );
        assert_eq!(
            detail(changes(json!([change(
                "/work/n",
                json!({ "type": "add" }),
                "hi\n"
            )]))),
            json!({ "type": "edit", "filePath": "n", "newString": "hi\n" })
        );
        let gone = detail(changes(json!([change(
            "/o",
            json!({ "type": "delete" }),
            "x\n"
        )])));
        let shown = "diff --git a//o b//o\n--- a//o\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-x";
        assert_eq!(gone["unifiedDiff"], shown);
    }

    #[test]
    fn several_changed_files_are_shown_together() {
        let update = json!({ "type": "update", "move_path": null });
        let both = detail(changes(json!([
            change("/work/new.txt", json!({ "type": "add" }), "hello\n"),
            change("/work/main.txt", update, "@@ -1 +1 @@\n-a\n+b\n"),
        ])));
        assert_eq!(both["filePath"], "new.txt");
        assert_eq!(
            both["unifiedDiff"],
            "diff --git a/new.txt b/new.txt\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,1 @@\n\
             +hello\n\ndiff --git a/main.txt b/main.txt\n--- a/main.txt\n+++ b/main.txt\n\
             @@ -1 +1 @@\n-a\n+b"
        );
    }

    #[test]
    fn a_long_preview_keeps_every_header_it_can() {
        let add = || json!({ "type": "add" });
        let long = "word\n".repeat(4_000);
        let two = json!([
            change("/work/a", add(), &long),
            change("/work/b", add(), &long)
        ]);
        let shown = detail(changes(two));
        let diff = shown["unifiedDiff"].as_str().unwrap();
        assert!(length(diff) <= DIFF_LIMIT);
        assert!(diff.contains("+++ b/a") && diff.contains("+++ b/b"));
        assert_eq!(diff.matches("...[truncated]").count(), 2);

        let many = (0..400).map(|n| change(&format!("/work/{n}"), add(), &long));
        let shown = detail(changes(many.collect()));
        let diff = shown["unifiedDiff"].as_str().unwrap();
        assert!(length(diff) <= DIFF_LIMIT);
        assert!(diff.ends_with("more files omitted]"));
    }

    #[test]
    fn a_tool_of_a_server_keeps_its_result_without_pictures() {
        let call = tool_call(
            &json!({
                "type": "mcpToolCall", "id": "c", "status": "completed", "server": "s",
                "tool": "t", "arguments": { "a": 1 },
                "result": { "content": [{ "type": "image", "data": "AA", "mimeType": "x" }] },
            }),
            "/work",
        )
        .unwrap();
        assert_eq!(call.name, "s.t");
        assert!(call.mcp.is_some());
        let content = json!([{ "type": "text", "text": "[image]" }]);
        assert_eq!(call.detail["output"]["content"], content);
    }

    #[test]
    fn a_search_lists_each_web_page_once() {
        let page = json!({ "url": "https://a.test", "title": "A" });
        let results = json!([page, page, { "url": "file:///x" }]);
        let search = json!({ "type": "webSearch", "id": "c", "query": "q", "results": results });
        let call = tool_call(&search, "/work").unwrap();
        assert_eq!(call.status, ToolStatus::Completed);
        assert_eq!(
            call.detail["webResults"],
            json!([{ "title": "A", "url": "https://a.test" }])
        );
    }

    #[test]
    fn a_helper_is_named_after_its_path() {
        let named = |path: &str| {
            let item = json!({
                "type": "subAgentActivity", "id": "a", "kind": "started", "agentThreadId": "t",
                "agentPath": path,
            });
            let detail = tool_call(&item, "/work").unwrap().detail;
            let field = |name: &str| detail[name].as_str().unwrap().to_owned();
            (field("subAgentType"), field("description"))
        };
        let pair = |name: &str, path: &str| (name.to_owned(), path.to_owned());
        assert_eq!(named("/root"), pair("Sub-agent", ""));
        assert_eq!(
            named("/root/fix_the-tests/two"),
            pair("Fix the tests / Two", "fix_the-tests/two")
        );
        assert_eq!(named("C:\\x\\my__agent"), pair("My agent", "my__agent"));
    }

    #[test]
    fn a_call_about_helpers_is_over_when_they_are() {
        let status = |tool: &str, call: &str, helper: &str| {
            let item = json!({
                "type": "collabAgentToolCall", "id": "a", "tool": tool, "status": call,
                "agentsStates": { "t": { "status": helper } },
            });
            tool_call(&item, "/work").unwrap().status
        };
        assert_eq!(
            status("spawnAgent", "completed", "pendingInit"),
            ToolStatus::Running
        );
        assert_eq!(
            status("spawnAgent", "completed", "errored"),
            ToolStatus::Running
        );
        assert_eq!(status("wait", "completed", "errored"), ToolStatus::Failed);
        assert_eq!(
            status("closeAgent", "completed", "running"),
            ToolStatus::Canceled
        );
        assert_eq!(
            status("sendInput", "completed", "running"),
            ToolStatus::Completed
        );
        assert_eq!(status("wait", "failed", "completed"), ToolStatus::Failed);
    }
}
