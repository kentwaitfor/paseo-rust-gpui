//! Follows the helpers that Claude starts. Claude Code tells what becomes of each of them, and
//! passes on what they say.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;

use indexmap::IndexMap;
use paseo_core::agents::subagents::{Change, Description, Status};
use paseo_core::timeline::{Item, ToolCall};
use serde_json::{Value, json};

use super::details::{Call, Progress};
use super::models;
use super::saved_subagents::Restored;
use super::tools::{self, Tools};
use crate::providers::What;

pub const HELPER: &str = "local_agent";
pub const WORKFLOW: &str = "local_workflow";
/// With this tool a helper hands in its report. The user sees it as what the helper says.
pub const HANDBACK: &str = "SubagentHandback";
const LONGEST_NAME: usize = 160;
const LARGEST_RESULT_FILE: u64 = 1024 * 1024;
const LONGEST_RESULT: usize = 100_000;

/// The helpers of one conversation. Each has the id of the call that started it first, also after
/// Claude wakes it up again with another call.
#[derive(Default)]
pub struct Subagents {
    /// Claude Code tells about its tasks. Old versions do not.
    announces: bool,
    known: IndexMap<String, Known>,
    /// The helper of each task.
    tasks: HashMap<String, String>,
    /// The helper that each call is about.
    calls: HashMap<String, String>,
    /// The helper that made a call.
    makers: HashMap<String, String>,
    /// The helper that began a task, such as a command in the background.
    owners: HashMap<String, String>,
    /// Tasks that are workflows, with the result that was shown last.
    workflows: HashMap<String, Option<String>>,
    tracks: IndexMap<String, Track>,
    /// Helpers from before the conversation was opened again, by their tasks. Claude wakes them
    /// up with these.
    asleep: HashMap<String, (Restored, Option<Status>)>,
}

/// A helper that Claude Code told about.
#[derive(Default)]
struct Known {
    status: Option<Status>,
    /// It goes on when the turn ends.
    in_background: bool,
    /// The row of its call already says what it is, or belongs to another helper.
    has_row: bool,
    looks: Looks,
    subtitle: Option<String>,
    settled: Option<Settled>,
}

/// A helper's call that Claude already has an answer to, while the helper works on.
struct Settled {
    call: ToolCall,
    input: Value,
    turn: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Looks {
    pub title: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub tokens: Option<f64>,
}

/// What a helper said so far.
#[derive(Default)]
struct Track {
    name: Option<String>,
    kind: Option<String>,
    description: Option<String>,
    /// Its calls without a result: the tool, and the input or `null`.
    open: HashMap<String, (String, Value)>,
    done: HashSet<String>,
}

/// What happened, and the turn that it belongs to if that is not the current one.
pub type News = (Option<String>, What);

impl Looks {
    /// The line below the helper's name.
    pub fn line(&self) -> Option<String> {
        let effort = self.effort.as_deref().map(|effort| match effort {
            "xhigh" => "Extra High".into(),
            effort => {
                let words = effort.split(|c: char| c == '-' || c == '_' || c.is_whitespace());
                let words = words.filter(|word| !word.is_empty()).map(capitalized);
                words.collect::<Vec<_>>().join(" ")
            }
        });
        let tokens = self.tokens.filter(|tokens| *tokens > 0.0);
        let tokens = tokens.map(|tokens| match tokens < 1000.0 {
            true => format!("{} tokens", tokens.round()),
            false => format!("{}k tokens", (tokens / 100.0).round() / 10.0),
        });
        let parts = [self.title.clone(), self.model.clone(), effort, tokens];
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

impl Known {
    fn looks_changed(&mut self) -> Option<String> {
        let line = self.looks.line()?;
        let new = self.subtitle.as_ref() != Some(&line);
        new.then(|| self.subtitle.insert(line).clone())
    }
}

impl Subagents {
    pub fn new(earlier: Vec<Restored>) -> Self {
        let named = earlier
            .into_iter()
            .map(|one| (one.task.clone(), (one, None)));
        Self {
            asleep: named.collect(),
            ..Self::default()
        }
    }

    /// Whether a task is a helper that clients know.
    pub fn is_task(&self, task: &str) -> bool {
        self.tasks.contains_key(task)
    }

    /// The helper that began a task which is no helper itself.
    pub fn owner(&self, task: Option<&str>, call: Option<&str>) -> Option<&str> {
        let by_task = task.and_then(|task| self.owners.get(task));
        let owner = by_task.or_else(|| self.makers.get(call?));
        owner.map(String::as_str)
    }

    /// Takes over one of Claude Code's messages about tasks.
    pub fn announced(&mut self, part: &str, message: &Value, tools: &Tools) -> Vec<What> {
        let Some(task) = message["task_id"].as_str() else {
            return vec![];
        };
        match part {
            "task_started" => self.started(task, message, tools),
            "task_updated" => {
                let patch = &message["patch"];
                if let (Some(known), Some(background)) =
                    (self.of_task(task), patch["is_backgrounded"].as_bool())
                {
                    known.in_background = background;
                }
                self.has_status(task, &patch["status"])
            }
            "task_progress" => self.used(task, &message["usage"]),
            "task_notification" => {
                let mut news = self.has_result(task, message);
                news.extend(self.used(task, &message["usage"]));
                news.extend(self.has_status(task, &message["status"]));
                news
            }
            _ => vec![],
        }
    }

    fn of_task(&mut self, task: &str) -> Option<&mut Known> {
        self.known.get_mut(self.tasks.get(task)?)
    }

    fn started(&mut self, task: &str, message: &Value, tools: &Tools) -> Vec<What> {
        self.announces = true;
        let call = text(&message["tool_use_id"]);
        let maker = call.and_then(|call| self.makers.get(call)).cloned();
        if let Some(maker) = &maker {
            self.owners.insert(task.into(), maker.clone());
        }
        let kind = message["task_type"].as_str().unwrap_or_default();
        let is_helper = match kind {
            "" => text(&message["subagent_type"]).is_some(),
            kind => kind == HELPER || kind == WORKFLOW,
        };
        let Some(call) = call.filter(|_| is_helper && message["skip_transcript"] != true) else {
            return vec![];
        };
        let is_workflow = kind == WORKFLOW;
        let description = text(&message["description"]);
        // The prompt of a workflow is a program, which is nothing for the user.
        let prompt = if is_workflow {
            description
        } else {
            text(&message["prompt"])
        };
        let background = message["is_backgrounded"].as_bool();
        let mut news = vec![];
        let mut shown = None;
        if let Some((restored, status)) = self.asleep.remove(task) {
            let known = Known {
                status,
                subtitle: restored.looks.line(),
                looks: restored.looks,
                ..Known::default()
            };
            self.known.insert(restored.id.clone(), known);
            self.calls.insert(restored.id.clone(), restored.id.clone());
            self.tasks.insert(task.into(), restored.id);
        }
        let id = if let Some(id) = self.tasks.get(task).cloned() {
            let known = self.known.entry(id.clone()).or_default();
            known.in_background = background.unwrap_or(known.in_background);
            if known.status.replace(Status::Running) != Some(Status::Running) {
                news.push(status(&id, Status::Running));
            }
            id
        } else {
            let name = tools.input(call).and_then(|input| text(&input["name"]));
            let title = match is_workflow {
                true => Some("Workflow"),
                false => name.or_else(|| text(&message["subagent_type"])),
            };
            let title = title.map(str::to_owned);
            let mut known = Known {
                status: Some(Status::Running),
                in_background: background == Some(true),
                has_row: is_workflow || maker.is_some(),
                ..Known::default()
            };
            known.looks.title.clone_from(&title);
            // The title alone is nothing new to show below itself.
            known.subtitle = known.looks.line();
            if is_workflow {
                self.workflows.insert(task.into(), None);
            }
            let description = description.map(str::to_owned);
            news.push(described(Description {
                id: call.into(),
                title: title.clone().map(Some),
                description: description.clone().map(Some),
                status: Some(Status::Running),
                tool_call_id: Some(Some(call.into())),
                parent_subagent_id: maker.map(Some),
                ..Description::default()
            }));
            self.tasks.insert(task.into(), call.into());
            if !known.has_row {
                shown = Some(row(call, title.as_deref(), description.as_deref()));
            }
            self.known.insert(call.into(), known);
            call.into()
        };
        self.calls.insert(call.into(), id.clone());
        if let Some(prompt) = prompt {
            let asked = Item::UserMessage {
                text: prompt.into(),
                message_id: None,
                client_message_id: None,
                images: vec![],
            };
            news.push(said(&id, asked));
        }
        news.extend(shown.map(|row| What::Item(row.into())));
        news
    }

    fn has_status(&mut self, task: &str, word: &Value) -> Vec<What> {
        let Some(new) = word.as_str().and_then(status_of) else {
            return vec![];
        };
        if let Some((restored, before)) = self.asleep.get_mut(task) {
            // Claude Code may tell that it stopped before it wakes it up.
            let changed = new != Status::Running && before.replace(new) != Some(new);
            let told = changed.then(|| status(&restored.id, new));
            return told.into_iter().collect();
        }
        let Some(id) = self.tasks.get(task).cloned() else {
            return vec![];
        };
        let Some(known) = self.known.get_mut(&id) else {
            return vec![];
        };
        if known.status.replace(new) == Some(new) {
            return vec![];
        }
        if new != Status::Running {
            // It says nothing more.
            known.settled = None;
            self.tracks.shift_remove(&id);
        }
        vec![status(&id, new)]
    }

    fn used(&mut self, task: &str, usage: &Value) -> Vec<What> {
        let Some(tokens) = usage["total_tokens"].as_f64() else {
            return vec![];
        };
        let Some(id) = self.tasks.get(task).cloned() else {
            return vec![];
        };
        self.looks(&id, |looks| looks.tokens = Some(tokens))
    }

    fn looks(&mut self, id: &str, change: impl FnOnce(&mut Looks)) -> Vec<What> {
        let Some(known) = self.known.get_mut(id) else {
            return vec![];
        };
        change(&mut known.looks);
        let line = known.looks_changed().map(|line| {
            described(Description {
                id: id.into(),
                subtitle: Some(Some(line)),
                ..Description::default()
            })
        });
        line.into_iter().collect()
    }

    /// Takes over how hard a helper thinks, which only Claude Code's hooks say.
    pub fn thinks(&mut self, task: &str, effort: &str) -> Vec<What> {
        let effort = effort.trim();
        match self.tasks.get(task.trim()).cloned() {
            Some(id) if !effort.is_empty() => {
                self.looks(&id, |looks| looks.effort = Some(effort.into()))
            }
            _ => vec![],
        }
    }

    fn has_result(&mut self, task: &str, message: &Value) -> Vec<What> {
        let (Some(last), Some(id)) = (self.workflows.get_mut(task), self.tasks.get(task)) else {
            return vec![];
        };
        let result = text(&message["output_file"]).and_then(result_of_workflow);
        match result {
            Some(result) if last.as_ref() != Some(&result) => {
                *last = Some(result.clone());
                let text = result;
                let message_id = None;
                vec![said(id, Item::AssistantMessage { text, message_id })]
            }
            _ => vec![],
        }
    }

    /// Takes over what a helper said. `parent` is the call that it belongs to.
    pub fn said(&mut self, message: &Value, parent: &str, tools: &Tools) -> Vec<News> {
        let id = self.calls.get(parent).cloned();
        if self.announces && id.is_none() {
            // Claude Code told about it in a way that says not to show it.
            return vec![];
        }
        let id = id.unwrap_or_else(|| parent.into());
        let mut news = self.runs_as(message, &id);
        let (mut track, new) = match self.tracks.shift_remove(&id) {
            Some(track) => (track, false),
            None => (Track::default(), true),
        };
        let settled = self.known.get(&id).and_then(|known| known.settled.as_ref());
        let open = tools.input(&id);
        let input = open.or_else(|| settled.map(|settled| &settled.input));
        let renamed = track.look(input.unwrap_or(&Value::Null));
        let items = track.items(message);
        let changed = renamed || new;
        if changed || !items.is_empty() {
            if self.known.is_empty() {
                news.push(track.described(&id, Status::Running));
            }
            news.extend(items.into_iter().map(|item| said(&id, item)));
        }
        let mut news: Vec<News> = news.into_iter().map(|what| (None, what)).collect();
        let has_row = self.known.get(&id).is_some_and(|known| known.has_row);
        if changed && !has_row && input.is_some() {
            let shown = row(&id, track.kind.as_deref(), track.description.as_deref());
            let (turn, call) = match settled {
                Some(settled) => {
                    let detail = shown.detail;
                    let call = settled.call.clone();
                    (settled.turn.clone(), ToolCall { detail, ..call })
                }
                None => (None, shown),
            };
            news.push((turn, What::Item(call.into())));
        }
        self.tracks.insert(id, track);
        news
    }

    /// Notes the calls of a helper, and the model that it has.
    fn runs_as(&mut self, message: &Value, id: &str) -> Vec<What> {
        if message["type"] != "assistant" || !self.known.contains_key(id) {
            return vec![];
        }
        for block in blocks(message) {
            if let ("tool_use", Some(call)) = (kind(block), block["id"].as_str()) {
                self.makers.insert(call.into(), id.into());
            }
        }
        let model = text(&message["message"]["model"]).and_then(models::shown);
        match model {
            Some(model) => self.looks(id, |looks| looks.model = Some(model)),
            None => vec![],
        }
    }

    /// Notes that Claude has the answer to a call. The helper may only have begun.
    pub fn settled(&mut self, call: &ToolCall, input: Option<Value>, turn: Option<&str>) {
        let Some(id) = self.calls.get(&call.call_id) else {
            return;
        };
        if let Some(known) = self.known.get_mut(id) {
            known.settled = Some(Settled {
                call: call.clone(),
                input: input.unwrap_or_default(),
                turn: turn.map(str::to_owned),
            });
        }
    }

    /// Takes over which helpers handed in their work, from a message of the conversation itself.
    pub fn answered(&mut self, message: &Value) -> Vec<What> {
        let mut news = vec![];
        for block in blocks(message).filter(|block| kind(block) == "tool_result") {
            let id = block["tool_use_id"].as_str().unwrap_or_default();
            let track = self.tracks.shift_remove(id);
            if let Some(track) = track.filter(|_| self.known.is_empty()) {
                let status = match block["is_error"] == true {
                    true => Status::Failed,
                    false => Status::Completed,
                };
                news.push(track.described(id, status));
            }
        }
        news
    }

    /// Old versions of Claude Code do not tell when a helper ends. It ends with the turn.
    pub fn turn_ended(&mut self, status: Status) -> Vec<What> {
        if !self.known.is_empty() {
            return vec![];
        }
        let tracks = std::mem::take(&mut self.tracks).into_iter();
        tracks
            .map(|(id, track)| track.described(&id, status))
            .collect()
    }

    /// The turn was stopped, and with it the helpers that are not in the background.
    pub fn turn_stopped(&mut self) -> Vec<What> {
        self.tracks.clear();
        self.all_become(Status::Canceled, |known| !known.in_background)
    }

    /// Claude Code ended, and all its helpers with it.
    pub fn lost(&mut self) -> Vec<What> {
        self.all_become(Status::Failed, |_| true)
    }

    fn all_become(&mut self, new: Status, which: impl Fn(&Known) -> bool) -> Vec<What> {
        let mut news = vec![];
        for (id, known) in &mut self.known {
            if known.status == Some(Status::Running) && which(known) {
                known.status = Some(new);
                news.push(status(id, new));
            }
        }
        news
    }
}

impl Track {
    /// Takes over how the call names the helper. Returns whether that is new.
    fn look(&mut self, input: &Value) -> bool {
        let mut changed = false;
        for (field, name) in [
            (&mut self.name, "name"),
            (&mut self.kind, "subagent_type"),
            (&mut self.description, "description"),
        ] {
            let words = input[name].as_str().unwrap_or_default().split_whitespace();
            let mut new = words.collect::<Vec<_>>().join(" ");
            if let Some((end, _)) = new.char_indices().nth(LONGEST_NAME) {
                new.truncate(end);
                new.push_str("...");
            }
            if !new.is_empty() && field.as_ref() != Some(&new) {
                *field = Some(new);
                changed = true;
            }
        }
        changed
    }

    fn described(&self, id: &str, status: Status) -> What {
        let title = self.name.as_ref().or(self.kind.as_ref());
        described(Description {
            id: id.into(),
            title: Some(Some(title.map_or("Claude subagent", |title| title).into())),
            description: Some(self.description.clone()),
            status: Some(status),
            tool_call_id: Some(Some(id.into())),
            ..Description::default()
        })
    }

    /// What a message adds to the helper's conversation.
    fn items(&mut self, message: &Value) -> Vec<Item> {
        let mut items = vec![];
        if message["type"] == "assistant" {
            let id = text(&message["message"]["id"]);
            let answer = |text: &str| Item::AssistantMessage {
                text: text.into(),
                message_id: id.map(str::to_owned),
            };
            for block in blocks(message) {
                match kind(block) {
                    "text" => items.extend(text(&block["text"]).map(answer)),
                    "thinking" => items.extend(
                        text(&block["thinking"]).map(|text| Item::Reasoning { text: text.into() }),
                    ),
                    "tool_use" if block["name"] == HANDBACK => {
                        self.done.extend(block["id"].as_str().map(str::to_owned));
                        let report = block["input"]["message"].as_str();
                        let report = report.filter(|report| !report.trim().is_empty());
                        items.extend(report.map(answer));
                    }
                    _ => {}
                }
            }
        }
        for block in blocks(message).filter(|block| kind(block).ends_with("tool_result")) {
            items.extend(self.result(block).map(Item::from));
        }
        for (id, tool, input) in calls(message) {
            if tool == HANDBACK || self.done.contains(&id) {
                continue;
            }
            let known = self.open.get(&id);
            if known.is_some_and(|(_, known)| !known.is_null() || input.is_null()) {
                continue;
            }
            let call = Call {
                id: &id,
                tool,
                input: &input,
            };
            items.push(call.shown(Progress::Running).into());
            self.open.insert(id, (tool.into(), input));
        }
        items
    }

    fn result(&mut self, block: &Value) -> Option<ToolCall> {
        let id = text(&block["tool_use_id"]).filter(|id| !self.done.contains(*id))?;
        let (tool, input) = match self.open.remove(id) {
            Some(open) => open,
            None => (text(&block["tool_name"])?.into(), Value::Null),
        };
        self.done.insert(id.into());
        let call = Call {
            id,
            tool: &tool,
            input: &input,
        };
        let error = (block["is_error"] == true).then(|| block.clone());
        Some(call.answered(&block["content"], error))
    }
}

/// The calls in a message, with the input or `null` if it is still to come.
fn calls(message: &Value) -> Vec<(String, &str, Value)> {
    let named = |block: &Value, number: usize, from: &str| -> Option<String> {
        let name = block["name"].as_str()?;
        let id = text(&block["id"]).map(str::to_owned);
        Some(id.unwrap_or_else(|| format!("{from}:{name}:{number}")))
    };
    let mut found = vec![];
    match message["type"].as_str().unwrap_or_default() {
        "assistant" => {
            for block in blocks(message).filter(|block| tools::is_call(block)) {
                if let Some(id) = named(block, found.len(), "assistant") {
                    let name = block["name"].as_str().unwrap_or_default();
                    found.push((id, name, block["input"].clone()));
                }
            }
        }
        "stream_event" if message["event"]["type"] == "content_block_start" => {
            let block = &message["event"]["content_block"];
            let number = message["event"]["index"].as_u64().unwrap_or_default();
            let number = usize::try_from(number).unwrap_or_default();
            if let Some(id) = named(block, number, "stream").filter(|_| tools::is_call(block)) {
                let name = block["name"].as_str().unwrap_or_default();
                let input = &block["input"];
                let begun = input.as_object().is_some_and(|input| !input.is_empty());
                let input = if begun { input.clone() } else { Value::Null };
                found.push((id, name, input));
            }
        }
        "tool_progress" => {
            if let Some(name) = text(&message["tool_name"]) {
                let id = text(&message["tool_use_id"]).map(str::to_owned);
                let id = id.unwrap_or_else(|| format!("progress:{name}"));
                found.push((id, name, Value::Null));
            }
        }
        _ => {}
    }
    found.retain(|(_, name, _)| !name.trim().is_empty());
    found
}

/// The row in the agent's own conversation.
fn row(id: &str, kind: Option<&str>, description: Option<&str>) -> ToolCall {
    let call = Call {
        id,
        tool: "Task",
        input: &Value::Null,
    };
    ToolCall {
        detail: card(kind, description),
        ..call.shown(Progress::Running)
    }
}

/// What the row of a helper's call says about it.
pub fn card(kind: Option<&str>, description: Option<&str>) -> Value {
    let mut detail = json!({ "type": "sub_agent" });
    if let Some(kind) = kind {
        detail["subAgentType"] = kind.into();
    }
    if let Some(description) = description {
        detail["description"] = description.into();
    }
    // Older apps want these two.
    detail["log"] = "".into();
    detail["actions"] = json!([]);
    detail
}

/// What came out of a workflow, from the file that Claude Code wrote.
fn result_of_workflow(file: &str) -> Option<String> {
    let mut contents = String::new();
    let file = File::open(file).ok()?;
    let mut file = file.take(LARGEST_RESULT_FILE + 1);
    file.read_to_string(&mut contents).ok()?;
    if contents.len() as u64 > LARGEST_RESULT_FILE {
        return None;
    }
    let output: Value = serde_json::from_str(&contents).ok()?;
    result_text(&output["result"])
}

/// The result of a workflow in words.
pub fn result_text(mut result: &Value) -> Option<String> {
    for _ in 0..8 {
        match result.as_object() {
            Some(only) if only.len() == 1 => result = only.values().next()?,
            _ => break,
        }
    }
    let mut text = match result {
        Value::Null => return None,
        Value::String(text) => text.trim().to_owned(),
        Value::Bool(_) | Value::Number(_) => result.to_string(),
        result => format!(
            "```json\n{}\n```",
            serde_json::to_string_pretty(result).ok()?
        ),
    };
    if let Some((end, _)) = text.char_indices().nth(LONGEST_RESULT) {
        text.truncate(end);
        text.push_str("\n\n…");
    }
    (!text.is_empty()).then_some(text)
}

/// What Claude Code's word for the state of a task means.
pub fn status_of(word: &str) -> Option<Status> {
    Some(match word {
        "pending" | "running" | "paused" => Status::Running,
        "completed" => Status::Completed,
        "failed" => Status::Failed,
        "killed" | "stopped" => Status::Canceled,
        _ => return None,
    })
}

pub fn blocks(message: &Value) -> impl Iterator<Item = &Value> {
    let blocks = message["message"]["content"].as_array();
    blocks.into_iter().flatten()
}

pub fn kind(block: &Value) -> &str {
    block["type"].as_str().unwrap_or_default()
}

pub fn text(value: &Value) -> Option<&str> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then_some(text)
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    let first = chars.next().map(char::to_uppercase);
    first.into_iter().flatten().chain(chars).collect()
}

fn described(description: Description) -> What {
    What::Subagent(Change::Described(Box::new(description)))
}

fn status(id: &str, status: Status) -> What {
    described(Description {
        id: id.into(),
        status: Some(status),
        ..Description::default()
    })
}

/// Something in the conversation of a helper.
pub fn said(id: &str, item: Item) -> What {
    What::Subagent(Change::Item {
        id: id.into(),
        item,
        at: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    /// Helpers next to the calls of the conversation itself.
    struct Scene(Subagents, Tools);

    fn scene() -> Scene {
        Scene(Subagents::default(), Tools::new("/w".into()))
    }

    impl Scene {
        fn calls(&mut self, id: &str, input: Value) {
            let block = json!({ "type": "tool_use", "id": id, "name": "Agent", "input": input });
            self.1.called(&block);
        }

        fn announced(&mut self, part: &str, task: &str, more: Value) -> Vec<String> {
            let mut message = more;
            message["task_id"] = task.into();
            shown(self.0.announced(part, &message, &self.1))
        }

        /// Starts a helper for a call.
        fn starts(&mut self, task: &str, call: &str, more: Value) -> Vec<String> {
            let mut message = json!({ "tool_use_id": call, "task_type": "local_agent",
                                      "subagent_type": "Explore", "prompt": "Look" });
            message
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            self.announced("task_started", task, message)
        }

        fn ends(&mut self, task: &str, more: Value) -> Vec<String> {
            self.announced("task_notification", task, more)
        }

        fn says(&mut self, parent: &str, block: Value) -> Vec<String> {
            let content = json!([block]);
            let message = json!({ "type": "assistant", "message": { "content": content } });
            self.frame(parent, &message)
        }

        fn frame(&mut self, parent: &str, message: &Value) -> Vec<String> {
            let news = self.0.said(message, parent, &self.1);
            shown(news.into_iter().map(|(_, what)| what).collect())
        }
    }

    fn text_of(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    fn shown(news: Vec<What>) -> Vec<String> {
        let item = |item: &Item| match item {
            Item::UserMessage { text, .. } => format!("asked {text}"),
            Item::AssistantMessage { text, .. } => format!("says {text}"),
            Item::ToolCall(call) => format!("{} {:?}", call.name, call.status),
            item => item.kind().into(),
        };
        let one = |what| match what {
            What::Item(row) => format!("row {}", item(&row)),
            What::Subagent(Change::Item { id, item: said, .. }) => format!("{id} {}", item(&said)),
            What::Subagent(Change::Described(about)) => {
                let named = |name: &str, value: Option<Option<String>>| {
                    value.flatten().map(|value| format!(" {name}={value}"))
                };
                let status = about.status.map(|status| format!(" {status:?}"));
                let parts = [
                    status,
                    named("title", about.title),
                    named("line", about.subtitle),
                    named("of", about.parent_subagent_id),
                ];
                let parts: String = parts.into_iter().flatten().collect();
                format!("{}{parts}", about.id)
            }
            _ => panic!("nothing that a helper does"),
        };
        news.into_iter().map(one).collect()
    }

    #[test]
    fn a_helper_is_followed_from_its_call_to_its_end() {
        let mut scene = scene();
        scene.calls("c", json!({ "name": "Looker", "subagent_type": "Explore" }));
        let want = ["c Running title=Looker", "c asked Look", "row Task Running"];
        assert_eq!(scene.starts("t", "c", json!({})), want);
        assert!(scene.0.is_task("t"));
        let run = json!({ "type": "tool_use", "id": "b", "name": "Bash", "input": {} });
        assert_eq!(scene.says("c", run), ["c Bash Running", "row Task Running"]);
        assert_eq!(scene.says("c", text_of(" Found ")), ["c says Found"]);
        assert_eq!(
            shown(scene.0.thinks("t", "xhigh")),
            ["c line=Looker · Extra High"]
        );
        assert!(scene.0.thinks("other", "high").is_empty());
        let usage = |tokens: u32| json!({ "usage": { "total_tokens": tokens } });
        let used = scene.announced("task_progress", "t", usage(850));
        assert_eq!(used, ["c line=Looker · Extra High · 850 tokens"]);
        let mut end = usage(12_345);
        end["status"] = "completed".into();
        let want = ["c line=Looker · Extra High · 12.3k tokens", "c Completed"];
        assert_eq!(scene.ends("t", end.clone()), want);
        assert!(scene.ends("t", end).is_empty());
    }

    #[test]
    fn a_helper_from_before_goes_on_under_its_old_id() {
        let restored = |task: &str, id: &str| Restored {
            task: task.into(),
            id: id.into(),
            looks: Looks {
                title: Some("Looker".into()),
                tokens: Some(850.0),
                ..Looks::default()
            },
        };
        let earlier = vec![restored("t", "c"), restored("u", "d")];
        let mut scene = Scene(Subagents::new(earlier), Tools::new("/w".into()));
        assert_eq!(
            scene.starts("t", "m", json!({})),
            ["c Running", "c asked Look"]
        );
        assert_eq!(scene.says("c", text_of("More")), ["c says More"]);
        let end = json!({ "tool_use_id": "m", "status": "completed" });
        assert_eq!(scene.ends("t", end), ["c Completed"]);
        // This one did not go on.
        let end = json!({ "status": "stopped" });
        assert_eq!(scene.ends("u", end.clone()), ["d Canceled"]);
        assert!(scene.ends("u", end).is_empty());
    }

    #[test]
    fn a_report_that_is_handed_in_is_what_the_helper_says() {
        let mut scene = scene();
        scene.starts("t", "c", json!({}));
        let hands_in = json!({ "type": "tool_use", "id": "h", "name": HANDBACK,
                               "input": { "message": "All good" } });
        assert_eq!(scene.says("c", hands_in), ["c says All good"]);
        let answer = json!([{ "type": "tool_result", "tool_use_id": "h", "content": "ok" }]);
        let answer = json!({ "type": "user", "message": { "content": answer } });
        assert!(scene.frame("c", &answer).is_empty());
    }

    #[test]
    fn a_helper_of_a_helper_and_a_command_belong_to_the_one_that_started_them() {
        let mut scene = scene();
        scene.starts("t", "c", json!({}));
        for (id, name) in [("inner", "Agent"), ("b", "Bash")] {
            scene.says(
                "c",
                json!({ "type": "tool_use", "id": id, "name": name, "input": {} }),
            );
        }
        let want = ["inner Running title=Explore of=c", "inner asked Look"];
        assert_eq!(scene.starts("t2", "inner", json!({})), want);
        let command = json!({ "tool_use_id": "b", "task_type": "local_bash" });
        assert!(scene.announced("task_started", "t3", command).is_empty());
        assert!(!scene.0.is_task("t3"));
        assert_eq!(scene.0.owner(Some("t3"), None), Some("c"));
        assert_eq!(scene.0.owner(None, Some("b")), Some("c"));
        assert_eq!(scene.0.owner(Some("other"), Some("other")), None);
    }

    #[test]
    fn tasks_that_are_not_for_the_user_stay_hidden() {
        let mut scene = scene();
        assert!(
            scene
                .starts("t", "c", json!({ "skip_transcript": true }))
                .is_empty()
        );
        assert!(
            scene
                .starts("t2", "c2", json!({ "task_type": "monitor" }))
                .is_empty()
        );
        for call in ["c", "c2"] {
            assert!(scene.says(call, text_of("secret")).is_empty());
        }
    }

    #[test]
    fn a_stopped_turn_ends_the_helpers_that_are_not_in_the_background() {
        let mut scene = scene();
        scene.starts("t", "c", json!({}));
        scene.starts("t2", "c2", json!({ "is_backgrounded": true }));
        assert_eq!(shown(scene.0.turn_stopped()), ["c Canceled"]);
        assert_eq!(shown(scene.0.lost()), ["c2 Failed"]);
        assert!(scene.0.lost().is_empty());
        // Claude wakes it up with another call, and it stays the same helper.
        let want = ["c Running", "c asked Look"];
        assert_eq!(scene.starts("t", "again", json!({})), want);
        assert_eq!(scene.says("again", text_of("Back")), ["c says Back"]);
    }

    #[test]
    fn a_helper_that_works_on_after_its_call_was_answered_keeps_the_answer() {
        let mut scene = scene();
        let input = json!({ "subagent_type": "Explore", "description": "Look around" });
        scene.calls("c", input.clone());
        scene.starts("t", "c", json!({ "is_backgrounded": true }));
        let answer = json!({ "tool_use_id": "c", "content": "launched" });
        let call = scene.1.finished(&answer, &Value::Null).unwrap();
        scene.0.settled(&call, Some(input), Some("first"));
        let message = json!({ "type": "assistant", "message": { "content": [text_of("Hi")] } });
        let news = scene.0.said(&message, "c", &scene.1);
        let Some((Some(turn), What::Item(Item::ToolCall(row)))) = news.last() else {
            panic!("no row");
        };
        assert_eq!((&**turn, row.status), ("first", call.status));
        assert_eq!(row.detail["type"], "sub_agent");
        assert_eq!(row.detail["description"], "Look around");
    }

    #[test]
    fn old_versions_show_a_helper_only_by_what_it_says() {
        let mut scene = scene();
        for id in ["a", "b", "d"] {
            scene.calls(id, json!({ "subagent_type": "Explore" }));
        }
        let want = ["a Running title=Explore", "a says Hi", "row Task Running"];
        assert_eq!(scene.says("a", text_of("Hi")), want);
        assert_eq!(
            scene.says("a", text_of("Ho")),
            ["a Running title=Explore", "a says Ho"]
        );
        scene.says("b", text_of("Hi"));
        scene.says("d", text_of("Hi"));
        let mut answered = |id: &str, failed: bool| {
            let block = json!({ "type": "tool_result", "tool_use_id": id, "is_error": failed });
            let message = json!({ "message": { "content": [block] } });
            shown(scene.0.answered(&message))
        };
        assert_eq!(answered("a", false), ["a Completed title=Explore"]);
        assert_eq!(answered("b", true), ["b Failed title=Explore"]);
        let ended = shown(scene.0.turn_ended(Status::Canceled));
        assert_eq!(ended, ["d Canceled title=Explore"]);
    }

    #[test]
    fn a_workflow_says_its_result_once() {
        let folder = TestFolder::new();
        let file = folder.0.join("result.json");
        let written = json!({ "result": { "answer": { "text": " Done " } } });
        std::fs::write(&file, written.to_string()).unwrap();
        let mut scene = scene();
        let flow =
            json!({ "task_type": "local_workflow", "description": "Steps", "prompt": "x()" });
        let want = ["w Running title=Workflow", "w asked Steps"];
        assert_eq!(scene.starts("t", "w", flow), want);
        let end = json!({ "status": "completed", "output_file": file });
        assert_eq!(scene.ends("t", end.clone()), ["w says Done", "w Completed"]);
        assert!(scene.ends("t", end).is_empty());

        std::fs::write(&file, r#"{ "result": { "a": 1, "b": 2 } }"#).unwrap();
        let result = result_of_workflow(file.to_str().unwrap());
        assert_eq!(
            result.unwrap(),
            "```json\n{\n  \"a\": 1,\n  \"b\": 2\n}\n```"
        );
        assert_eq!(result_of_workflow("/missing"), None);
    }
}
