//! What an agent's tools do, in the form that a conversation shows.

use std::collections::HashMap;

use paseo_core::timeline::{McpTool, ToolCall, ToolStatus};
use serde_json::{Map, Value, json};

/// What a command that the daemon runs for the agent has done so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Printed {
    pub output: String,
    /// `None` while it runs, and after a signal.
    pub exit_code: Option<i32>,
}

/// The commands that the daemon runs for the agent, by id.
pub type Commands = HashMap<String, Printed>;

/// A tool call, as far as the agent told.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub id: String,
    pub title: String,
    /// The agent's word for what the tool does, such as `execute`.
    pub kind: Option<String>,
    name: Option<String>,
    pub mcp: Option<McpTool>,
    status: Option<String>,
    content: Value,
    locations: Value,
    /// `None` if the agent did not say, which is not the same as `null`.
    input: Option<Value>,
    output: Option<Value>,
}

impl Tool {
    /// `servers` are the names of the agent's tool servers. An update leaves out what stays.
    pub fn new(id: &str, update: &Value, before: Option<&Self>, servers: &[String]) -> Self {
        let text = |name: &str| update[name].as_str().map(str::to_owned);
        let value = |name: &str| update.get(name).cloned();
        let filled = |text: &Value| {
            let text = text.as_str().filter(|text| !text.is_empty());
            text.map(str::to_owned)
        };
        let name = filled(&update["name"]).or_else(|| filled(&update["_meta"]["tool_name"]));
        let name = name.or_else(|| before?.name.clone());
        let mcp = name.as_deref().and_then(|name| mcp_tool(name, servers));
        Self {
            id: id.into(),
            title: text("title")
                .or_else(|| Some(before?.title.clone()))
                .unwrap_or_else(|| id.into()),
            kind: text("kind").or_else(|| before?.kind.clone()),
            mcp: mcp.or_else(|| before?.mcp.clone()),
            name,
            status: text("status").or_else(|| before?.status.clone()),
            content: value("content")
                .or_else(|| Some(before?.content.clone()))
                .unwrap_or_default(),
            locations: value("locations")
                .or_else(|| Some(before?.locations.clone()))
                .unwrap_or_default(),
            input: value("rawInput").or_else(|| before?.input.clone()),
            output: value("rawOutput").or_else(|| before?.output.clone()),
        }
    }

    /// What the conversation calls it.
    pub fn name(&self) -> &str {
        self.kind.as_deref().unwrap_or(&self.title)
    }

    pub fn status(&self) -> ToolStatus {
        match self.status.as_deref() {
            Some("completed") => ToolStatus::Completed,
            Some("failed") => ToolStatus::Failed,
            _ => ToolStatus::Running,
        }
    }

    pub fn shown(&self, commands: &Commands) -> ToolCall {
        let status = self.status();
        let failed = status == ToolStatus::Failed;
        let mut metadata = Map::new();
        if let Some(kind) = &self.kind {
            metadata.insert("kind".into(), kind.as_str().into());
        }
        metadata.insert("title".into(), self.title.as_str().into());
        ToolCall {
            agent_message: None,
            call_id: self.id.clone(),
            name: self.name().into(),
            mcp: self.mcp.clone(),
            status,
            error: failed.then(|| json!({ "message": self.error() })),
            detail: self.detail(commands),
            metadata: Some(metadata),
        }
    }

    fn error(&self) -> &str {
        let output = self.output();
        let error = output.as_str();
        let error = error.or_else(|| text(output, &["message", "error"]));
        error.unwrap_or("Tool call failed")
    }

    fn input(&self) -> &Value {
        self.input.as_ref().unwrap_or(&Value::Null)
    }

    fn output(&self) -> &Value {
        self.output.as_ref().unwrap_or(&Value::Null)
    }

    pub fn detail(&self, commands: &Commands) -> Value {
        let (input, output) = (self.input(), self.output());
        let written = written(&self.content);
        let written = written.as_deref();
        let title = &*self.title;
        let place = || {
            let place = self.locations[0]["path"].as_str();
            let place = place.or_else(|| text(input, &["path", "filePath", "file"]));
            place.unwrap_or(title)
        };
        let command = self.command(commands);
        match self.kind.as_deref() {
            Some("read") => fields([
                ("type", Some("read".into())),
                ("filePath", Some(place().into())),
                (
                    "content",
                    some(written.or_else(|| text(output, &["content", "text"]))),
                ),
                ("offset", number(input, &["offset", "line"])),
                ("limit", number(input, &["limit"])),
            ]),
            Some(kind @ ("edit" | "delete")) => {
                let change = parts(&self.content).find(|part| part["type"] == "diff");
                let change = change.unwrap_or(&Value::Null);
                let new = match kind {
                    "delete" => Some(""),
                    _ => change["newText"]
                        .as_str()
                        .or_else(|| text(input, &["newText", "newString"])),
                };
                let old = change["oldText"].as_str();
                fields([
                    ("type", Some("edit".into())),
                    ("filePath", Some(place().into())),
                    (
                        "oldString",
                        some(old.or_else(|| text(input, &["oldText", "oldString"]))),
                    ),
                    ("newString", some(new)),
                    ("unifiedDiff", some(written)),
                ])
            }
            Some("search") => self.search(written),
            Some("execute") => {
                let usual = shell_command(input).unwrap_or_else(|| title.into());
                let printed = command.map(|command| &*command.output);
                let printed = printed.or(written);
                let printed = printed.or_else(|| text(output, &["output", "text"]));
                let code = command.and_then(|command| command.exit_code);
                fields([
                    ("type", Some("shell".into())),
                    ("command", Some(usual.into())),
                    ("cwd", some(text(input, &["cwd"]))),
                    ("output", some(printed)),
                    (
                        "exitCode",
                        code.map(Value::from)
                            .or_else(|| number(output, &["exitCode"])),
                    ),
                ])
            }
            Some("fetch") => fields([
                ("type", Some("fetch".into())),
                ("url", some(text(input, &["url"]).or(Some(title)))),
                ("prompt", some(text(input, &["prompt"]))),
                (
                    "result",
                    some(written.or_else(|| text(output, &["result", "text", "content"]))),
                ),
                ("code", number(output, &["status", "code"])),
            ]),
            Some("think") => self.plain("brain", written, output),
            Some("switch_mode") => self.plain("sparkles", written, input),
            _ => match (command, written) {
                (Some(command), _) => json!({
                    "type": "shell",
                    "command": title,
                    "output": command.output,
                    "exitCode": command.exit_code,
                }),
                (None, Some(_)) => self.plain("wrench", written, &Value::Null),
                (None, None) => json!({ "type": "unknown", "input": input, "output": output }),
            },
        }
    }

    /// The daemon's command that the agent shows here, if it is still known.
    fn command<'a>(&self, commands: &'a Commands) -> Option<&'a Printed> {
        let shown = parts(&self.content).find(|part| part["type"] == "terminal")?;
        commands.get(shown["terminalId"].as_str()?)
    }

    fn plain(&self, icon: &str, written: Option<&str>, otherwise: &Value) -> Value {
        let text = match otherwise {
            _ if written.is_some() => written.map(str::to_owned),
            Value::Null => None,
            Value::String(text) => Some(text.clone()),
            other => Some(other.to_string()),
        };
        fields([
            ("type", Some("plain_text".into())),
            ("label", Some(self.title.as_str().into())),
            ("icon", Some(icon.into())),
            ("text", text.map(Value::from)),
        ])
    }

    fn search(&self, written: Option<&str>) -> Value {
        let (input, output) = (self.input(), self.output());
        // How OpenAI's interface tells what a search on the web did. Some agents pass it on.
        let action = &output["action"];
        let known = matches!(
            text(action, &["type"]),
            Some("search" | "open_page" | "find_in_page")
        );
        let action = if known { action } else { &Value::Null };
        let found = self.found_on_web(action);
        let query = text(input, &["query", "pattern"])
            .or_else(|| text(action, &["query"]))
            .or_else(|| text(action, &["url"]))
            .unwrap_or(&self.title);
        let on_web = known || !found.is_empty();
        let paths = self.locations.as_array().map(|places| {
            let paths = places.iter().map(|place| place["path"].clone());
            Value::Array(paths.collect())
        });
        fields([
            ("type", Some("search".into())),
            ("query", Some(query.into())),
            (
                "toolName",
                Some(if on_web { "web_search" } else { "search" }.into()),
            ),
            (
                "content",
                some(written.or_else(|| text(output, &["content", "text"]))),
            ),
            ("filePaths", paths),
            ("webResults", (!found.is_empty()).then(|| found.into())),
        ])
    }

    fn found_on_web(&self, action: &Value) -> Vec<Value> {
        let output = self.output();
        let lists = [&action["sources"], &output["sources"], &output["results"]];
        let listed = lists.into_iter().flat_map(parts);
        let listed = listed.map(|one| (&one["url"], one["title"].as_str()));
        let links = parts(&self.content).filter(|part| part["type"] == "content");
        let links = links.map(|part| &part["content"]);
        let links = links.filter(|link| link["type"] == "resource_link");
        let links = links.map(|link| {
            let title = link["title"].as_str().or_else(|| link["name"].as_str());
            (&link["uri"], title)
        });
        let opened = (action["type"] == "open_page").then(|| (&action["url"], None));
        let mut found: Vec<Value> = vec![];
        for (url, title) in listed.chain(links).chain(opened) {
            let Some(url) = url.as_str().filter(|url| is_web(url)) else {
                continue;
            };
            if found.iter().any(|known| known["url"] == url) {
                continue;
            }
            let title = title.filter(|title| !title.trim().is_empty());
            found.push(json!({ "title": title.unwrap_or(url), "url": url }));
        }
        found
    }
}

/// Reads the server and the tool out of a name that has both. Only a server that the agent has
/// counts, because nothing else says where its name ends.
pub fn mcp_tool(name: &str, servers: &[String]) -> Option<McpTool> {
    let mut servers: Vec<_> = servers.iter().collect();
    servers.sort();
    servers.dedup();
    let mut fitting = servers.into_iter().filter_map(|server| {
        let starts = [
            format!("mcp__{server}__"),
            format!("mcp_{server}_"),
            format!("{server}."),
        ];
        let mut tools = starts
            .iter()
            .filter_map(|start| name.strip_prefix(&**start));
        let tool = tools.find(|tool| !tool.is_empty())?;
        Some(McpTool {
            server: server.clone(),
            tool: tool.into(),
        })
    });
    let tool = fitting.next();
    tool.filter(|_| fitting.next().is_none())
}

/// The text of a piece of a message. Empty if there is none.
pub fn plain(content: &Value) -> String {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    match content["type"].as_str() {
        Some("text") => text(&content["text"]),
        Some("resource_link") => text(
            content
                .get("title")
                .filter(|t| t.is_string())
                .unwrap_or(&content["uri"]),
        ),
        Some("resource") => {
            let resource = &content["resource"];
            match resource["text"].as_str() {
                Some(text) => text.into(),
                None => {
                    let kind = resource["mimeType"].as_str().unwrap_or("binary");
                    format!("[resource:{kind}]")
                }
            }
        }
        Some("image") => "[image]".into(),
        Some("audio") => "[audio]".into(),
        _ => String::new(),
    }
}

/// The text among what a tool gave. `None` if there is none.
pub fn written(content: &Value) -> Option<String> {
    let texts = parts(content).filter(|part| part["type"] == "content");
    let texts = texts.map(|part| plain(&part["content"]));
    let texts: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

pub fn parts(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

fn is_web(url: &str) -> bool {
    let starts = |start: &str| {
        let beginning = url.get(..start.len());
        beginning.is_some_and(|beginning| beginning.eq_ignore_ascii_case(start))
    };
    starts("http://") || starts("https://")
}

/// The first of these that says something.
pub fn text<'a>(record: &'a Value, names: &[&str]) -> Option<&'a str> {
    let mut texts = names.iter().filter_map(|name| record.get(*name)?.as_str());
    texts.find(|text| !text.trim().is_empty())
}

fn number(record: &Value, names: &[&str]) -> Option<Value> {
    let mut numbers = names.iter().filter_map(|name| record.get(*name));
    numbers.find(|number| number.is_number()).cloned()
}

fn shell_command(input: &Value) -> Option<String> {
    let command = text(input, &["command"])?;
    let arguments = parts(&input["args"]).filter_map(Value::as_str);
    let words: Vec<_> = [command].into_iter().chain(arguments).collect();
    Some(words.join(" "))
}

pub fn some(text: Option<&str>) -> Option<Value> {
    text.map(Value::from)
}

pub fn fields<const N: usize>(fields: [(&str, Option<Value>); N]) -> Value {
    let known = fields.into_iter();
    let known = known.filter_map(|(name, value)| Some((name.to_owned(), value?)));
    Value::Object(known.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(update: Value) -> Tool {
        Tool::new("t", &update, None, &[])
    }

    fn detail(update: Value) -> Value {
        tool(update).detail(&Commands::new())
    }

    fn says(text: &str) -> Value {
        json!([{ "type": "content", "content": { "type": "text", "text": text } }])
    }

    #[test]
    fn an_update_keeps_what_it_does_not_name() {
        let servers = ["docs".to_owned()];
        let first = json!({
            "title": "Look", "kind": "read", "name": "mcp__docs__find", "rawInput": { "path": "/a" },
        });
        let first = Tool::new("t", &first, None, &servers);
        assert_eq!(first.status(), ToolStatus::Running);
        let later = json!({ "status": "completed", "rawOutput": { "text": "hi" } });
        let later = Tool::new("t", &later, Some(&first), &servers).shown(&Commands::new());
        assert_eq!(
            (&*later.name, later.status),
            ("read", ToolStatus::Completed)
        );
        assert_eq!(later.mcp.unwrap().tool, "find");
        let want = json!({ "type": "read", "filePath": "/a", "content": "hi" });
        assert_eq!(later.detail, want);
        let want = json!({ "kind": "read", "title": "Look" });
        assert_eq!(Value::Object(later.metadata.unwrap()), want);
    }

    #[test]
    fn a_tool_without_a_title_goes_by_its_id_and_a_failure_says_why() {
        let shown = |output: Value| {
            let update = json!({ "status": "failed", "rawOutput": output });
            tool(update).shown(&Commands::new())
        };
        assert_eq!(shown(Value::Null).name, "t");
        let why = |output| shown(output).error.unwrap()["message"].clone();
        assert_eq!(why(json!("no")), "no");
        assert_eq!(why(json!({ "error": "bad" })), "bad");
        assert_eq!(why(Value::Null), "Tool call failed");
    }

    #[test]
    fn an_edit_shows_both_texts() {
        let content = json!([{ "type": "diff", "path": "/a", "oldText": "x", "newText": "y" }]);
        let update = json!({
            "kind": "edit", "locations": [{ "path": "/a" }], "content": content,
        });
        let want = json!({ "type": "edit", "filePath": "/a", "oldString": "x", "newString": "y" });
        assert_eq!(detail(update), want);
        let deleted = detail(json!({ "kind": "delete", "title": "/b" }));
        let want = json!({ "type": "edit", "filePath": "/b", "newString": "" });
        assert_eq!(deleted, want);
    }

    #[test]
    fn a_command_of_the_daemon_shows_what_it_printed() {
        let printed = Printed {
            output: "hi\n".into(),
            exit_code: Some(0),
        };
        let commands = Commands::from([("c".to_owned(), printed)]);
        let content = json!([{ "type": "terminal", "terminalId": "c" }]);
        let update = json!({
            "kind": "execute", "content": content,
            "rawInput": { "command": "echo", "args": ["hi"], "cwd": "/w" },
        });
        let want = json!({
            "type": "shell", "command": "echo hi", "cwd": "/w", "output": "hi\n", "exitCode": 0,
        });
        assert_eq!(tool(update.clone()).detail(&commands), want);
        let unknown = tool(update).detail(&Commands::new());
        assert_eq!(unknown["output"], Value::Null);
        let other = tool(json!({ "title": "Run", "content": content })).detail(&commands);
        assert_eq!(
            (&other["type"], &other["command"]),
            (&json!("shell"), &json!("Run"))
        );
    }

    #[test]
    fn a_search_on_the_web_lists_each_page_once() {
        let page = json!({ "url": "https://a.example", "title": "A" });
        let update = json!({
            "kind": "search", "title": "Search", "rawOutput": {
                "action": { "type": "search", "query": "q", "sources": [page, page] },
                "results": [{ "url": "ftp://b.example" }, { "url": "HTTPS://c.example" }],
            },
        });
        let want = json!({
            "type": "search", "query": "q", "toolName": "web_search", "webResults": [
                page, { "title": "HTTPS://c.example", "url": "HTTPS://c.example" },
            ],
        });
        assert_eq!(detail(update), want);
        let update = json!({
            "kind": "search", "rawInput": { "pattern": "p" }, "locations": [{ "path": "/a" }],
        });
        let want = json!({
            "type": "search", "query": "p", "toolName": "search", "filePaths": ["/a"],
        });
        assert_eq!(detail(update), want);
    }

    #[test]
    fn other_tools_show_their_text_or_everything() {
        let update = json!({ "title": "Do", "content": says("done") });
        let want = json!({ "type": "plain_text", "label": "Do", "text": "done", "icon": "wrench" });
        assert_eq!(detail(update), want);
        let update = json!({ "kind": "think", "title": "Hm", "rawOutput": { "a": 1 } });
        assert_eq!(detail(update)["text"], r#"{"a":1}"#);
        let update = json!({ "kind": "other", "rawInput": { "a": 1 } });
        let want = json!({ "type": "unknown", "input": { "a": 1 }, "output": null });
        assert_eq!(detail(update), want);
        let update = json!({ "kind": "fetch", "title": "u", "rawOutput": { "status": 200 } });
        assert_eq!(
            detail(update),
            json!({ "type": "fetch", "url": "u", "code": 200 })
        );
    }

    #[test]
    fn a_name_that_two_servers_claim_stays_unread() {
        let servers = ["a".to_owned(), "a_b".to_owned()];
        assert!(mcp_tool("mcp_a_b_c", &servers).is_none());
        assert_eq!(mcp_tool("mcp_a_x", &servers).unwrap().tool, "x");
        assert_eq!(mcp_tool("a.x", &servers).unwrap().tool, "x");
        assert!(mcp_tool("mcp__c__x", &servers).is_none());
    }
}
