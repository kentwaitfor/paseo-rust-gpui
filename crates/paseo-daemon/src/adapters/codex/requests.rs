//! What Codex asks the user, and the user's answers in Codex's words.

use paseo_core::agents::{Action, Answer, Request, RequestKind};
use paseo_core::timeline::{McpTool, ToolCall, ToolStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::conversation::text;
use super::{ID, items};
use crate::providers::What;

/// Ways to allow more than one call of a server's tool: Codex's name, the button and its label.
const LASTING: [(&str, &str, &str); 2] = [
    ("session", "mcp_persist_session", "Allow for this session"),
    ("always", "mcp_persist_always", "Always allow"),
];

/// A question that waits for the user.
pub struct Pending {
    /// Codex's number for it.
    pub id: Value,
    pub request: Request,
    pub kind: Kind,
    /// The tool call that it is about.
    item: String,
}

pub enum Kind {
    Command,
    Files,
    Questions(Vec<Question>),
    /// A server wants to know something. Codex uses it to ask before it calls the server's tool.
    Server {
        lasting: Vec<&'static str>,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    id: String,
    header: String,
    question: String,
    #[serde(default, deserialize_with = "or_none")]
    options: Vec<Choice>,
    #[serde(
        default,
        deserialize_with = "is_true",
        skip_serializing_if = "std::ops::Not::not"
    )]
    multi_select: bool,
    /// Whether the user may write an answer of their own.
    #[serde(
        default,
        deserialize_with = "is_true",
        skip_serializing_if = "std::ops::Not::not"
    )]
    is_other: bool,
    /// Whether the answer must not be shown.
    #[serde(
        default,
        deserialize_with = "is_true",
        skip_serializing_if = "std::ops::Not::not"
    )]
    is_secret: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Choice {
    label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
}

fn or_none<'de, D: serde::Deserializer<'de>>(options: D) -> Result<Vec<Choice>, D::Error> {
    Option::deserialize(options).map(Option::unwrap_or_default)
}

/// Anything else than `true` counts as no.
fn is_true<'de, D: serde::Deserializer<'de>>(flag: D) -> Result<bool, D::Error> {
    Value::deserialize(flag).map(|flag| flag == true)
}

impl Pending {
    /// Whether one of the agent's helpers asks, and not the agent itself.
    pub fn is_from_other(&self, thread: &str) -> bool {
        let metadata = self.request.metadata.as_ref();
        let asks = metadata.and_then(|metadata| metadata.get("threadId")?.as_str());
        asks.is_some_and(|asks| asks != thread)
    }

    pub fn command(id: Value, params: &Value, cwd: &str) -> Option<Self> {
        let item = text(&params["itemId"])?;
        let command = text(&params["command"]);
        let place = params["cwd"].as_str();
        let mut input = Map::new();
        for name in ["command", "cwd"] {
            if let Some(value) = text(&params[name]) {
                input.insert(name.into(), value.into());
            }
        }
        let (title, detail) = match &command {
            Some(command) => (
                format!("Run command: {command}"),
                items::command_detail(command, Some(place.unwrap_or(cwd))),
            ),
            None => {
                let input = json!({ "command": null, "cwd": place });
                let detail = json!({ "type": "unknown", "input": input, "output": null });
                ("Run command".into(), detail)
            }
        };
        // One command can ask more than once.
        let name = text(&params["approvalId"]).unwrap_or_else(|| item.clone());
        let mut request = request(&name, "CodexBash", title, params);
        request.input = Some(input);
        request.detail = Some(detail);
        Some(Self {
            id,
            request,
            kind: Kind::Command,
            item,
        })
    }

    pub fn files(id: Value, params: &Value, detail: Option<&Value>) -> Option<Self> {
        let item = text(&params["itemId"])?;
        let detail = detail.cloned().unwrap_or_else(|| {
            let input = json!({ "reason": params["reason"] });
            json!({ "type": "unknown", "input": input, "output": null })
        });
        let title = match detail["filePath"].as_str() {
            Some(path) => format!("Apply file changes: {path}"),
            None => "Apply file changes".into(),
        };
        let mut request = request(&item, "CodexFileChange", title, params);
        request.detail = Some(detail);
        Some(Self {
            id,
            request,
            kind: Kind::Files,
            item,
        })
    }

    pub fn question(id: Value, params: &Value) -> Option<Self> {
        let item = text(&params["itemId"])?;
        let questions = params["questions"].as_array().into_iter().flatten();
        let questions = questions.filter_map(|question| Question::deserialize(question).ok());
        let questions: Vec<_> = questions.collect();
        let mut request = request(&item, "request_user_input", "Question".into(), params);
        request.kind = RequestKind::Question;
        request.description = None;
        request.detail = Some(plain(&formatted(&questions)));
        let shown = json!(questions);
        request.input = Some(Map::from_iter([("questions".into(), shown.clone())]));
        let metadata = request.metadata.get_or_insert_default();
        metadata.insert("questions".into(), shown);
        Some(Self {
            id,
            request,
            kind: Kind::Questions(questions),
            item,
        })
    }

    /// `None` if the server wants more than a yes or no, which Paseo has no form for.
    pub fn server(id: Value, params: &Value) -> Option<Self> {
        let server = text(&params["serverName"])?;
        let required = params["requestedSchema"]["required"].as_array();
        if params["mode"] == "url" || required.is_some_and(|fields| !fields.is_empty()) {
            return None;
        }
        let meta = &params["_meta"];
        let offered = |name: &str| match &meta["persist"] {
            Value::Array(ways) => ways.iter().any(|way| way == name),
            way => way == name,
        };
        let lasting: Vec<_> = LASTING.iter().filter(|(name, ..)| offered(name)).collect();
        let button = |id: &str, label: &str, behavior: &str, variant: &str| Action {
            id: id.into(),
            label: label.into(),
            behavior: behavior.into(),
            variant: Some(variant.into()),
            intent: None,
        };
        let actions = (!lasting.is_empty()).then(|| {
            let mut deny = button("deny", "Deny", "deny", "danger");
            deny.intent = Some("dismiss".into());
            let more = lasting.iter();
            let more = more.map(|(_, id, label)| button(id, label, "allow", "secondary"));
            let once = button("allow_once", "Allow once", "allow", "primary");
            [deny].into_iter().chain(more).chain([once]).collect()
        });
        let title = format!("MCP approval: {server}");
        let mut request = request(
            &Uuid::new_v4().to_string(),
            "CodexMcpElicitation",
            title,
            params,
        );
        let tool = text(&meta["tool_name"]);
        if let Some(tool) = tool.filter(|_| meta["codex_approval_kind"] == "mcp_tool_call") {
            request.name = format!("{server}.{tool}");
            let server = server.clone();
            request.mcp = Some(McpTool { server, tool });
        }
        request.description = Some(params["message"].as_str().unwrap_or_default().into());
        let fields = |names: &[&str]| {
            let fields = names.iter();
            let fields = fields.map(|name| ((*name).to_owned(), params[*name].clone()));
            Some(fields.collect::<Map<_, _>>())
        };
        request.input = fields(&["mode", "requestedSchema", "url"]);
        request.metadata = fields(&["threadId", "turnId", "serverName", "elicitationId"]);
        request.actions = actions;
        let lasting = lasting.iter().map(|(name, ..)| *name).collect();
        Some(Self {
            id,
            request,
            kind: Kind::Server { lasting },
            item: String::new(),
        })
    }

    /// The question as a tool call, if a conversation shows it like that.
    pub fn line(
        &self,
        status: ToolStatus,
        answers: Option<&Map<String, Value>>,
        error: Option<Value>,
    ) -> Option<ToolCall> {
        let Kind::Questions(questions) = &self.kind else {
            return None;
        };
        let mut shown = formatted(questions);
        let mut metadata = Map::from_iter([("questions".into(), json!(questions))]);
        if let Some(answers) = answers {
            let lines = answers.iter().map(|(id, given)| {
                let given = given.as_array().into_iter().flatten();
                let given: Vec<_> = given.filter_map(Value::as_str).collect();
                format!("{id}: {}", given.join(", "))
            });
            let lines: Vec<_> = lines.collect();
            if !lines.is_empty() {
                shown = format!("{shown}\n\nAnswers:\n\n{}", lines.join("\n"));
            }
            metadata.insert("answers".into(), json!(answers));
        }
        Some(ToolCall {
            call_id: self.item.clone(),
            agent_message: None,
            name: "request_user_input".into(),
            mcp: None,
            status,
            error,
            detail: plain(&shown),
            metadata: Some(metadata),
        })
    }

    /// What Codex gets for the user's answer, and what the conversation shows about it.
    pub fn reply(&self, answer: &Answer) -> (Value, Option<ToolCall>) {
        let (decision, why) = match answer {
            Answer::Allow { .. } => ("accept", None),
            Answer::Deny {
                message, interrupt, ..
            } => {
                let stop = *interrupt == Some(true);
                let decision = if stop { "cancel" } else { "decline" };
                (decision, Some((message.as_deref(), stop)))
            }
        };
        match &self.kind {
            Kind::Command | Kind::Files => {
                let refused = why.map(|(message, _)| self.refused(message));
                (json!({ "decision": decision }), refused)
            }
            Kind::Server { lasting } => {
                let chosen = match answer {
                    Answer::Allow {
                        selected_action_id: Some(id),
                        ..
                    } => LASTING.iter().find(|(_, button, _)| button == id),
                    _ => None,
                };
                let lasts = chosen.filter(|(name, ..)| lasting.contains(name));
                let meta = lasts.map(|(name, ..)| json!({ "persist": name }));
                let content = why.is_none().then(|| json!({}));
                let reply = json!({ "action": decision, "content": content, "_meta": meta });
                (reply, None)
            }
            Kind::Questions(questions) => match (answer, why) {
                (Answer::Deny { .. }, Some((_, true))) => {
                    let line = self.line(ToolStatus::Canceled, None, None);
                    (json!({ "answers": {} }), line)
                }
                (Answer::Deny { .. }, why) => {
                    let message = why.and_then(|(message, _)| message);
                    let error = json!({ "message": message.unwrap_or("Question dismissed") });
                    let line = self.line(ToolStatus::Failed, None, Some(error));
                    (json!({ "answers": {} }), line)
                }
                (Answer::Allow { updated_input, .. }, _) => {
                    let answers = answers(questions, updated_input.as_ref());
                    let line = self.line(ToolStatus::Completed, Some(&answers), None);
                    let wrapped = answers.into_iter();
                    let wrapped = wrapped.map(|(id, given)| (id, json!({ "answers": given })));
                    (json!({ "answers": wrapped.collect::<Map<_, _>>() }), line)
                }
            },
        }
    }

    fn refused(&self, message: Option<&str>) -> ToolCall {
        let name = match self.kind {
            Kind::Files => "apply_patch",
            _ => "shell",
        };
        let metadata = json!({ "permissionRequestId": self.request.id, "denied": true });
        ToolCall {
            call_id: self.item.clone(),
            agent_message: None,
            name: name.into(),
            mcp: None,
            status: ToolStatus::Failed,
            error: Some(json!({ "message": message.unwrap_or("Permission denied") })),
            detail: self.request.detail.clone().unwrap_or_default(),
            metadata: metadata.as_object().cloned(),
        }
    }

    pub fn answered(self, answer: Answer) -> What {
        What::Answered {
            request: self.request.id,
            answer,
        }
    }
}

fn request(id: &str, name: &str, title: String, params: &Value) -> Request {
    let names = ["itemId", "threadId", "turnId"].into_iter();
    let metadata = names.map(|name| (name.to_owned(), params[name].clone()));
    Request {
        id: format!("permission-{id}"),
        provider: ID.into(),
        name: name.into(),
        mcp: None,
        kind: RequestKind::Tool,
        title: Some(title),
        description: params["reason"].as_str().map(str::to_owned),
        input: None,
        detail: None,
        suggestions: None,
        actions: None,
        metadata: Some(metadata.collect()),
    }
}

fn plain(text: &str) -> Value {
    json!({ "type": "plain_text", "text": text, "icon": "brain" })
}

fn formatted(questions: &[Question]) -> String {
    let blocks = questions.iter().map(|question| {
        let line = format!("{}: {}", question.header, question.question);
        let labels: Vec<_> = question
            .options
            .iter()
            .map(|option| &*option.label)
            .collect();
        if labels.is_empty() {
            line
        } else {
            format!("{line}\nOptions: {}", labels.join(", "))
        }
    });
    blocks.collect::<Vec<_>>().join("\n\n")
}

/// The app gives answers by header. Without any, the first choice of each question counts, as in
/// Paseo.
fn answers(questions: &[Question], input: Option<&Map<String, Value>>) -> Map<String, Value> {
    let given = input.and_then(|input| input.get("answers"));
    let answers = questions.iter().filter_map(|question| {
        let answer = given?[&question.header].as_str()?.trim();
        let parts: Vec<_> = match question.multi_select {
            true => answer.split(',').map(str::trim).collect(),
            false => vec![answer],
        };
        let parts = parts.into_iter().filter(|part| !part.is_empty());
        let parts: Vec<_> = parts.collect();
        (!parts.is_empty()).then(|| (question.id.clone(), json!(parts)))
    });
    let answers: Map<_, _> = answers.collect();
    if !answers.is_empty() {
        return answers;
    }
    let first = questions.iter().filter_map(|question| {
        let first = question.options.first()?.label.trim();
        Some((question.id.clone(), json!([first])))
    });
    first.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow(input: Value, action: Option<&str>) -> Answer {
        Answer::Allow {
            selected_action_id: action.map(str::to_owned),
            updated_input: input.as_object().cloned(),
            updated_permissions: None,
        }
    }

    #[test]
    fn answers_go_back_under_the_questions_own_names() {
        let params = json!({ "itemId": "c", "threadId": "t", "turnId": "n", "questions": [
            { "id": "q1", "header": "Color", "question": "Which?", "multiSelect": true,
              "options": [{ "label": "Red" }, { "label": "Blue" }] },
            { "id": "q2", "header": "Name", "question": "Whose?", "options": null },
        ] });
        let pending = Pending::question(json!(3), &params).unwrap();
        let shown = "Color: Which?\nOptions: Red, Blue\n\nName: Whose?";
        assert_eq!(pending.request.detail.as_ref().unwrap()["text"], shown);

        let given = json!({ "answers": { "Color": "Red, Blue", "Name": " Ann " } });
        let (reply, line) = pending.reply(&allow(given, None));
        let expected =
            json!({ "q1": { "answers": ["Red", "Blue"] }, "q2": { "answers": ["Ann"] } });
        assert_eq!(reply["answers"], expected);
        let text = &line.unwrap().detail["text"];
        assert_eq!(
            text,
            &format!("{shown}\n\nAnswers:\n\nq1: Red, Blue\nq2: Ann")
        );

        let (reply, _) = pending.reply(&allow(json!({}), None));
        assert_eq!(reply["answers"], json!({ "q1": { "answers": ["Red"] } }));
        let (reply, line) = pending.reply(&Answer::too_late("no"));
        assert_eq!(reply, json!({ "answers": {} }));
        assert_eq!(line.unwrap().status, ToolStatus::Failed);
    }

    #[test]
    fn a_question_tells_how_it_may_be_answered() {
        let params = json!({ "itemId": "c", "questions": [
            { "id": "q1", "header": "Key", "question": "Which?", "options": [],
              "isOther": true, "isSecret": true },
            { "id": "q2", "header": "Name", "question": "Whose?", "options": [],
              "isOther": false, "isSecret": null },
        ] });
        let pending = Pending::question(json!(6), &params).unwrap();
        let expected = json!([
            { "id": "q1", "header": "Key", "question": "Which?", "options": [],
              "isOther": true, "isSecret": true },
            { "id": "q2", "header": "Name", "question": "Whose?", "options": [] },
        ]);
        assert_eq!(pending.request.input.unwrap()["questions"], expected);
    }

    #[test]
    fn a_servers_tool_can_be_allowed_for_longer_only_if_codex_offers_it() {
        let params = json!({
            "serverName": "files", "mode": "form", "message": "Read?",
            "_meta": { "persist": ["session"], "tool_name": "read",
                       "codex_approval_kind": "mcp_tool_call" },
        });
        let pending = Pending::server(json!(4), &params).unwrap();
        assert_eq!(pending.request.name, "files.read");
        assert_eq!(pending.request.actions.as_ref().unwrap().len(), 3);
        let (reply, _) = pending.reply(&allow(json!({}), Some("mcp_persist_session")));
        let session = json!({ "persist": "session" });
        assert_eq!(
            reply,
            json!({ "action": "accept", "content": {}, "_meta": session })
        );
        let (reply, _) = pending.reply(&allow(json!({}), Some("mcp_persist_always")));
        assert_eq!(reply["_meta"], Value::Null);
    }

    #[test]
    fn a_refusal_that_also_stops_cancels() {
        let params = json!({ "itemId": "c", "command": "ls", "approvalId": "a" });
        let pending = Pending::command(json!(5), &params, "/work").unwrap();
        assert_eq!(pending.request.id, "permission-a");
        let stop = Answer::Deny {
            selected_action_id: None,
            message: None,
            interrupt: Some(true),
        };
        let (reply, line) = pending.reply(&stop);
        assert_eq!(reply, json!({ "decision": "cancel" }));
        let line = line.unwrap();
        assert_eq!(line.call_id, "c");
        assert_eq!(line.error, Some(json!({ "message": "Permission denied" })));
    }
}
