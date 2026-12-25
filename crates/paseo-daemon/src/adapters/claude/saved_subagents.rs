//! Finds what the helpers of a saved conversation did. Claude Code keeps their work in a folder
//! next to the conversation, and in the conversation itself how each one was started and ended.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use paseo_core::agents::subagents::{Change, Description, Status};
use paseo_core::timeline::Item;
use serde_json::Value;

use super::background::{END, MARK, Notice};
use super::models;
use super::replay::{Replay, time};
use super::subagents::{HANDBACK, Looks, blocks, kind, result_text, status_of, text};
use super::text::is_interrupted;
use super::transcripts::{entries, records};

/// What is known about the helpers of a conversation.
#[derive(Default)]
pub struct Saved {
    /// The helpers and what they did, in order.
    pub changes: Vec<Change>,
    pub known: Vec<Restored>,
    /// The ids of all helpers.
    pub ids: HashSet<String>,
    /// The helper that made each call.
    pub makers: HashMap<String, String>,
    /// How the calls of the conversation itself name the helpers that they start.
    pub named: HashMap<String, Named>,
}

/// A helper that Claude may wake up again.
#[derive(Debug, Clone)]
pub struct Restored {
    /// Claude Code's name for its work, which stays the same.
    pub task: String,
    pub id: String,
    pub looks: Looks,
}

#[derive(Debug, Clone, Default)]
pub struct Named {
    pub title: Option<String>,
    pub description: Option<String>,
}

/// What Claude Code notes next to a helper's work.
struct Note {
    kind: Option<String>,
    description: Option<String>,
    call: Option<String>,
    depth: Option<f64>,
    finished: bool,
}

/// A helper whose place is not known yet.
struct Child {
    agent: String,
    files: Vec<PathBuf>,
    /// What it says about its own helpers.
    facts: Facts,
}

/// What a conversation says about the helpers that it started.
#[derive(Default)]
struct Facts {
    calls: HashMap<String, Named>,
    /// The call for each helper, as old versions of Claude Code tell it.
    links: HashMap<String, String>,
    outcomes: HashMap<String, Outcome>,
    /// The helper that a message is for, by the call that sent it.
    woken: HashMap<String, String>,
    /// The last call that woke a helper.
    last_woken: HashMap<String, String>,
    workflows: HashSet<String>,
    /// The runs of workflows, each with its call.
    runs: Vec<(String, String)>,
}

#[derive(Clone)]
struct Outcome {
    status: Status,
    /// The call that woke the helper, if this is about the work after that.
    woken_by: Option<String>,
}

/// How a helper's own conversation ends.
#[derive(Default)]
struct Tail {
    status: Option<Status>,
    /// The call that handed in the report, and whether that worked.
    handed_in: Option<(String, bool)>,
}

/// Reads what the helpers of the conversation in `file` did.
pub fn read(file: &Path, replay: &mut Replay) -> io::Result<Saved> {
    let folder = file.with_extension("");
    let work = folder.join("subagents");
    let mut files = vec![file.to_owned()];
    let mut flows: IndexMap<String, Vec<PathBuf>> = IndexMap::new();
    let mut notes = HashMap::new();
    let mut folders = vec![work.clone()];
    while let Some(folder) = folders.pop() {
        let mut found = entries(&folder)?;
        found.sort();
        for path in found {
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.ends_with(".jsonl") {
                let inside = path.strip_prefix(&work).unwrap_or(&path);
                let parts: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
                match &parts[..] {
                    [first, run, _, ..] if first == "workflows" => {
                        flows.entry(run.to_string()).or_default().push(path);
                    }
                    _ => files.push(path),
                }
            } else if let Some(agent) = name.strip_prefix("agent-")
                && let Some(agent) = agent.strip_suffix(".meta.json")
                && let Some(note) = Note::read(&path)
            {
                notes.insert(agent.to_owned(), note);
            }
        }
    }

    let calls = |agent: &str| {
        notes
            .get(agent)
            .and_then(|note: &Note| note.call.as_deref())
    };
    let mut parent = Facts::default();
    let mut children: IndexMap<String, Child> = IndexMap::new();
    for path in &files {
        records(path, |record| {
            if record["isSidechain"] != true {
                if path == file {
                    parent.take(&record, calls);
                }
                return;
            }
            let Some(agent) = record["agentId"].as_str() else {
                return;
            };
            let child = children.entry(agent.into()).or_insert_with(|| Child {
                agent: agent.into(),
                files: vec![],
                facts: Facts::default(),
            });
            if child.files.last() != Some(path) {
                child.files.push(path.clone());
            }
            child.facts.take(&record, calls);
        })?;
    }

    let mut saved = Saved::default();
    let depth = |child: &Child| {
        let note = notes.get(&child.agent);
        note.and_then(|note| note.depth).unwrap_or(1.0)
    };
    let mut left: Vec<_> = children.into_values().collect();
    left.sort_by(|a, b| depth(a).partial_cmp(&depth(b)).unwrap_or(Ordering::Equal));
    // A helper counts only if somebody who counts started it. Other work lies in the folder too.
    let mut proven: IndexMap<String, Facts> = IndexMap::new();
    let mut before = usize::MAX;
    while left.len() < before {
        before = left.len();
        for index in (0..left.len()).rev() {
            let agent = &left[index].agent;
            let call = notes.get(agent).and_then(|note| note.call.as_deref());
            let of_parent = parent.call_of(agent, call).map(|id| (None, &parent, id));
            let found = of_parent.or_else(|| {
                let started = |(owner, facts): (&String, &'_ Facts)| {
                    facts.call_of(agent, call).map(|id| (owner.clone(), id))
                };
                let (owner, id) = proven.iter().find_map(started)?;
                let facts = &proven[&owner];
                Some((Some(owner), facts, id))
            });
            let Some((owner, facts, id)) = found else {
                continue;
            };
            let child = &left[index];
            saved.add_child(child, notes.get(agent), owner, facts, &id, replay)?;
            let child = left.remove(index);
            proven.insert(id, child.facts);
        }
    }
    let mut runs = entries(&folder.join("workflows"))?;
    runs.sort();
    for run in runs {
        saved.add_workflow(&run, &parent, &flows, replay)?;
    }
    saved.named = parent.calls;
    Ok(saved)
}

impl Saved {
    fn add_child(
        &mut self,
        child: &Child,
        note: Option<&Note>,
        owner: Option<String>,
        facts: &Facts,
        id: &str,
        replay: &mut Replay,
    ) -> io::Result<()> {
        let named = facts.calls.get(id).cloned().unwrap_or_default();
        let title = named
            .title
            .or_else(|| note.and_then(|note| note.kind.clone()));
        let description = named.description;
        let description = description.or_else(|| note.and_then(|note| note.description.clone()));
        let mut looks = Looks {
            title: title.clone(),
            ..Looks::default()
        };
        let mut tail = Tail::default();
        let mut items = vec![];
        let mut times: Option<(Option<String>, Option<String>)> = None;
        replay.begins();
        for file in &child.files {
            records(file, |record| {
                if record["isSidechain"] != true || record["agentId"] != child.agent.as_str() {
                    return;
                }
                let at = time(&record["timestamp"]);
                let (_, last) = times.get_or_insert_with(|| (at.clone(), None));
                last.clone_from(&at);
                if record["type"] == "assistant" {
                    let message = &record["message"];
                    let model = message["model"].as_str().and_then(models::shown);
                    looks.model = model.or(looks.model.take());
                    let effort = text(&record["effort"]).map(str::to_owned);
                    looks.effort = effort.or(looks.effort.take());
                    looks.tokens = tokens(&message["usage"]).or(looks.tokens);
                    for block in blocks(&record).filter(|block| kind(block) == "tool_use") {
                        if let Some(call) = block["id"].as_str() {
                            self.makers.insert(call.into(), id.into());
                        }
                    }
                }
                tail.take(&record);
                let said = replay.items(&record).into_iter();
                items.extend(said.map(|item| (item, at.clone())));
            })?;
        }
        let (first, last) = times.unwrap_or_default();
        self.ids.insert(id.into());
        self.describe(Description {
            id: id.into(),
            title: title.map(Some),
            description: description.map(Some),
            status: Some(Status::Running),
            tool_call_id: Some(Some(id.into())),
            parent_subagent_id: owner.map(Some),
            at: first,
            ..Description::default()
        });
        let used = looks.tokens.is_some_and(|tokens| tokens > 0.0);
        if looks.model.is_some() || looks.effort.is_some() || used {
            self.describe(Description {
                id: id.into(),
                subtitle: looks.line().map(Some),
                at: last.clone(),
                ..Description::default()
            });
        }
        self.known.push(Restored {
            task: child.agent.clone(),
            id: id.into(),
            looks,
        });
        for (item, at) in items {
            self.say(id, item, at);
        }
        let told = facts.outcomes.get(id).map(|outcome| outcome.status);
        let finished = note.is_some_and(|note| note.finished);
        if let Some(status) = told.or_else(|| tail.outcome(finished)) {
            self.describe(Description {
                id: id.into(),
                status: Some(status),
                at: last,
                ..Description::default()
            });
        }
        Ok(())
    }

    /// `file` says how the run of a workflow went.
    fn add_workflow(
        &mut self,
        file: &Path,
        parent: &Facts,
        flows: &IndexMap<String, Vec<PathBuf>>,
        replay: &mut Replay,
    ) -> io::Result<()> {
        if !(file.is_file() && file.extension().is_some_and(|kind| kind == "json")) {
            return Ok(());
        }
        let Some(run) = read_object(file) else {
            return Ok(());
        };
        let Some(run_id) = run["runId"].as_str() else {
            return Ok(());
        };
        let started = |(run, call): &&(String, String)| {
            run == run_id && parent.workflows.contains(call.as_str())
        };
        let Some((_, id)) = parent.runs.iter().rfind(started) else {
            return Ok(());
        };
        let description = text(&run["summary"]).or_else(|| text(&run["workflowName"]));
        #[expect(clippy::cast_possible_truncation, reason = "it is a time")]
        let start = run["startTime"].as_f64().map(|at| at as i64);
        let start = start.and_then(|at| jiff::Timestamp::from_millisecond(at).ok());
        let start = start.map(|at| format!("{at:.3}"));
        let end = run["timestamp"].as_str().and_then(|at| at.parse().ok());
        let end = end.map(|at: jiff::Timestamp| format!("{at:.3}"));
        self.ids.insert(id.clone());
        self.describe(Description {
            id: id.clone(),
            title: Some(Some("Workflow".into())),
            description: description.map(|text| Some(text.into())),
            status: Some(Status::Running),
            tool_call_id: Some(Some(id.clone())),
            at: start.clone(),
            ..Description::default()
        });
        if let Some(description) = description {
            let asked = Item::UserMessage {
                text: description.into(),
                message_id: None,
                client_message_id: None,
                images: vec![],
            };
            self.say(id, asked, start);
        }

        // The prompts of its agents are parts of a program.
        let mut work: Vec<(Option<jiff::Timestamp>, Value)> = vec![];
        for file in flows.get(run_id).into_iter().flatten() {
            records(file, |record| {
                let answers = blocks(&record).any(|block| kind(block) == "tool_result");
                if record["type"] != "user" || answers {
                    let at = time(&record["timestamp"]).and_then(|at| at.parse().ok());
                    work.push((at, record));
                }
            })?;
        }
        work.sort_by_key(|(at, _)| (at.is_none(), *at));
        let result = result_text(&run["result"]);
        let mut said_already = false;
        replay.begins();
        for (_, record) in work {
            let at = time(&record["timestamp"]);
            for item in replay.items(&record) {
                if let Item::AssistantMessage { text, .. } = &item {
                    said_already |= result.as_deref().map(str::trim) == Some(text.trim());
                }
                self.say(id, item, at.clone());
            }
        }
        if let Some(text) = result.filter(|_| !said_already) {
            let message_id = None;
            self.say(id, Item::AssistantMessage { text, message_id }, end.clone());
        }
        let looks = Looks {
            title: Some("Workflow".into()),
            model: text(&run["defaultModel"]).and_then(models::shown),
            tokens: run["totalTokens"].as_f64(),
            effort: None,
        };
        self.describe(Description {
            id: id.clone(),
            subtitle: looks.line().map(Some),
            at: end.clone(),
            ..Description::default()
        });
        let state = run["status"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let status = match &*state {
            "completed" => Status::Completed,
            "canceled" | "cancelled" | "killed" | "stopped" => Status::Canceled,
            // Also one that seems to run, because nothing can come from it any more.
            _ => Status::Failed,
        };
        self.describe(Description {
            id: id.clone(),
            status: Some(status),
            at: end,
            ..Description::default()
        });
        Ok(())
    }

    fn describe(&mut self, description: Description) {
        self.changes.push(Change::Described(Box::new(description)));
    }

    /// Adds something to the conversation of a helper.
    pub fn say(&mut self, id: &str, item: Item, at: Option<String>) {
        let id = id.into();
        self.changes.push(Change::Item { id, item, at });
    }
}

impl Note {
    fn read(file: &Path) -> Option<Self> {
        let note = read_object(file)?;
        let text = |name: &str| note[name].as_str().map(str::to_owned);
        Some(Self {
            kind: text("agentType"),
            description: text("description"),
            call: text("toolUseId").map(|call| call.trim().to_owned()),
            depth: note["spawnDepth"].as_f64(),
            finished: note["finished"] == true,
        })
    }
}

impl Facts {
    /// The call that started a helper. `noted` is what Claude Code wrote next to its work.
    fn call_of(&self, agent: &str, noted: Option<&str>) -> Option<String> {
        let known = |call: &&str| self.calls.contains_key(*call);
        let linked = || self.links.get(agent).map(String::as_str).filter(known);
        noted.filter(known).or_else(linked).map(str::to_owned)
    }

    fn take<'a>(&mut self, record: &Value, noted: impl Fn(&str) -> Option<&'a str>) {
        self.take_notice(record, noted);
        let kind_of_record = record["type"].as_str().unwrap_or_default();
        for block in blocks(record) {
            let id = block["id"].as_str();
            if let ("tool_use", Some(id)) = (kind(block), id) {
                let input = &block["input"];
                match block["name"].as_str().unwrap_or_default() {
                    "Task" | "Agent" if kind_of_record == "assistant" => {
                        let title = text(&input["name"]).or_else(|| text(&input["subagent_type"]));
                        let named = Named {
                            title: title.map(str::to_owned),
                            description: text(&input["description"]).map(str::to_owned),
                        };
                        self.calls.insert(id.into(), named);
                    }
                    "SendMessage" if kind_of_record == "assistant" => {
                        if let Some(to) = text(&input["to"]) {
                            self.woken.insert(id.into(), to.into());
                        }
                    }
                    "Workflow" if !id.trim().is_empty() => {
                        self.workflows.insert(id.trim().into());
                    }
                    _ => {}
                }
            }
            if kind(block) == "tool_result"
                && let Some(call) = block["tool_use_id"].as_str()
            {
                if let Some(run) = run_in(&block["content"]) {
                    self.runs.push((run, call.trim().into()));
                }
                if kind_of_record == "user" {
                    self.take_result(call, block, &record["toolUseResult"]);
                }
            }
        }
    }

    fn take_result(&mut self, call: &str, block: &Value, result: &Value) {
        let failed = block["is_error"] == true;
        if !failed
            && result["success"] == true
            && let Some(agent) = text(&result["resumedAgentId"])
            && let Some(woken) = self.woken.get_mut(call)
        {
            *woken = agent.into();
            self.last_woken.insert(agent.into(), call.into());
        }
        if result["status"] != "async_launched" {
            let status = if failed {
                Status::Failed
            } else {
                Status::Completed
            };
            let woken_by = None;
            self.outcomes
                .insert(call.into(), Outcome { status, woken_by });
        }
        if self.calls.contains_key(call)
            && let Some(agent) = agent_in(&block["content"])
        {
            self.links.insert(agent, call.into());
        }
    }

    /// Takes over how a helper ended, if the record tells that.
    fn take_notice<'a>(&mut self, record: &Value, noted: impl Fn(&str) -> Option<&'a str>) {
        let notice = match record["type"].as_str().unwrap_or_default() {
            "user" if record["origin"]["kind"] == "task-notification" => Notice::from_user(record),
            "queue-operation" => {
                let content = record["content"].as_str().unwrap_or_default().trim();
                let whole = content.starts_with(MARK) && content.ends_with(END);
                whole.then(|| Notice::from_system(record))
            }
            "system" if record["subtype"] == "task_notification" => {
                Some(Notice::from_system(record))
            }
            _ => None,
        };
        let Some(notice) = notice else { return };
        let Some(status) = notice.status.as_deref().and_then(status_of) else {
            return;
        };
        if let Some(call) = &notice.call {
            // A helper that was woken keeps its task, but this names the call that woke it.
            let woken = self.woken.get(call);
            let woken = woken.filter(|agent| notice.tasks.first() == Some(*agent));
            let first = woken.and_then(|agent| self.call_of(agent, noted(agent)));
            let woken_by = first.is_some().then(|| call.clone());
            let id = first.unwrap_or_else(|| call.clone());
            self.outcomes.insert(id, Outcome { status, woken_by });
            return;
        }
        // Claude Code only guesses this when it finds no sign of an end.
        let guessed = status == Status::Canceled
            && notice.summary.as_deref().is_some_and(|summary| {
                summary.starts_with("Background agent \"")
                    && summary.ends_with("\" didn't finish before the previous session ended")
            });
        for task in &notice.tasks {
            let Some(id) = self.links.get(task) else {
                continue;
            };
            let knows_better = self.outcomes.get(id).is_some_and(|before| {
                before.status == Status::Completed
                    && before.woken_by.is_some()
                    && before.woken_by.as_ref() == self.last_woken.get(task)
            });
            if !(guessed && knows_better) {
                let woken_by = None;
                self.outcomes
                    .insert(id.clone(), Outcome { status, woken_by });
            }
        }
    }
}

impl Tail {
    fn take(&mut self, record: &Value) {
        let content = &record["message"]["content"];
        match record["type"].as_str().unwrap_or_default() {
            "assistant" if record["message"]["stop_reason"] == "end_turn" => {
                *self = Self {
                    status: Some(Status::Completed),
                    handed_in: None,
                };
            }
            "assistant" => {
                let handback = |block: &&Value| {
                    kind(block) == "tool_use"
                        && block["name"] == HANDBACK
                        && block["id"].is_string()
                };
                let call = blocks(record).find(handback);
                let call = call.and_then(|block| block["id"].as_str());
                *self = Self {
                    status: None,
                    handed_in: call.map(|call| (call.into(), false)),
                };
            }
            "user" => {
                let texts = blocks(record).filter(|block| kind(block) == "text");
                let mut texts: Vec<_> = texts.filter_map(|block| block["text"].as_str()).collect();
                texts.extend(content.as_str());
                if !texts.is_empty() {
                    let stopped = texts.into_iter().any(is_interrupted);
                    *self = Self {
                        status: stopped.then_some(Status::Canceled),
                        handed_in: None,
                    };
                } else if let Some((call, delivered)) = &mut self.handed_in {
                    let answer = blocks(record).find(|block| {
                        kind(block) == "tool_result" && block["tool_use_id"] == call.as_str()
                    });
                    if let Some(answer) = answer {
                        *delivered = answer["is_error"] != true;
                    }
                }
            }
            _ => {}
        }
    }

    /// `finished` is whether Claude Code noted the end.
    fn outcome(self, finished: bool) -> Option<Status> {
        let delivered = matches!(self.handed_in, Some((_, true)));
        let done = finished && delivered;
        self.status.or(done.then_some(Status::Completed))
    }
}

/// How full the helper's memory was, as Claude Code counts it.
fn tokens(usage: &Value) -> Option<f64> {
    let names = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
        "output_tokens",
    ];
    let counts: Vec<_> = names
        .iter()
        .filter_map(|name| usage[*name].as_f64())
        .collect();
    (!counts.is_empty()).then(|| counts.iter().sum())
}

fn read_object(file: &Path) -> Option<Value> {
    let contents = fs::read(file).ok()?;
    let value: Value = serde_json::from_slice(&contents).ok()?;
    value.is_object().then_some(value)
}

/// The helper that an answer names.
fn agent_in(content: &Value) -> Option<String> {
    let content = content.to_string();
    let named = |rest: &str| {
        let rest = rest.trim_start();
        let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        let end = rest.find(|c| !is_part(c)).unwrap_or(rest.len());
        (end > 0).then(|| rest[..end].to_owned())
    };
    content.split("agentId:").skip(1).find_map(named)
}

/// The run of a workflow that an answer names.
fn run_in(content: &Value) -> Option<String> {
    let texts = content.as_array().into_iter().flatten();
    let texts = texts.filter(|block| kind(block) == "text");
    let texts: Vec<_> = texts.filter_map(|block| block["text"].as_str()).collect();
    let whole = content.as_str().map(str::to_owned);
    let whole = whole.unwrap_or_else(|| texts.join("\n"));
    whole.lines().find_map(|line| {
        let run = line.strip_prefix("Run ID:")?.trim_start();
        let rest = run.strip_prefix("wf_")?;
        let is_part = |c: char| c.is_ascii_alphanumeric() || c == '-';
        let end = rest.find(|c| !is_part(c)).unwrap_or(rest.len());
        (end > 0).then(|| run[..end + 3].to_owned())
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::adapters::claude::replay;
    use crate::adapters::files::TestFolder;

    /// A saved conversation with the files of its helpers.
    struct Conversation(TestFolder);

    impl Conversation {
        fn new() -> Self {
            Self(TestFolder::new())
        }

        fn file(&self) -> PathBuf {
            self.0.0.join("one.jsonl")
        }

        fn write(&self, name: &str, records: &[Value]) {
            let file = self.0.0.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let lines: String = records.iter().map(|record| format!("{record}\n")).collect();
            fs::write(file, lines).unwrap();
        }

        fn says(&self, records: &[Value]) {
            self.write("one.jsonl", records);
        }

        fn helper(&self, agent: &str, note: Value, records: &[Value]) {
            let mut records = records.to_vec();
            for record in &mut records {
                record["isSidechain"] = true.into();
                record["agentId"] = agent.into();
            }
            self.write(&format!("one/subagents/agent-{agent}.jsonl"), &records);
            self.write(&format!("one/subagents/agent-{agent}.meta.json"), &[note]);
        }

        /// What the helpers did, in short.
        fn news(&self) -> Vec<String> {
            let changes = replay::read(&self.file(), "/w").unwrap().subagents;
            let shown = |change| match change {
                Change::Item { id, item, .. } => match item {
                    Item::UserMessage { text, .. } => format!("{id} asked {text}"),
                    Item::AssistantMessage { text, .. } => format!("{id} says {text}"),
                    Item::ToolCall(call) => format!("{id} {} {:?}", call.name, call.status),
                    item => format!("{id} {}", item.kind()),
                },
                Change::Described(about) => {
                    let named = |name: &str, value: Option<Option<String>>| {
                        let value = value.flatten();
                        value.map_or_else(String::new, |value| format!(" {name}={value}"))
                    };
                    let status = about.status.map(|status| format!(" {status:?}"));
                    let status = status.unwrap_or_default();
                    let title = named("title", about.title);
                    let line = named("line", about.subtitle);
                    let owner = named("of", about.parent_subagent_id);
                    format!("{}{status}{title}{line}{owner}", about.id)
                }
                Change::Removed { id } => format!("{id} removed"),
            };
            changes.into_iter().map(shown).collect()
        }

        /// How the only helper ended.
        fn end(&self) -> Option<String> {
            let last = self.news().pop()?;
            last.strip_prefix("c ").map(str::to_owned)
        }
    }

    fn said(content: Value) -> Value {
        json!({ "type": "assistant", "message": { "content": content } })
    }

    fn heard(content: Value) -> Value {
        json!({ "type": "user", "message": { "content": content } })
    }

    fn uses(id: &str, name: &str, input: Value) -> Value {
        json!({ "type": "tool_use", "id": id, "name": name, "input": input })
    }

    fn answers(id: &str, content: &str) -> Value {
        json!({ "type": "tool_result", "tool_use_id": id, "content": content })
    }

    fn text_of(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    fn told(task: &str, call: &str, status: &str) -> Value {
        let text = format!(
            "{MARK}<task-id>{task}</task-id><tool-use-id>{call}</tool-use-id>\
             <status>{status}</status>{END}"
        );
        let mut record = heard(text.into());
        record["origin"] = json!({ "kind": "task-notification" });
        record
    }

    fn launched(call: &str, content: &str) -> Value {
        let mut record = heard(json!([answers(call, content)]));
        record["toolUseResult"] = json!({ "status": "async_launched" });
        record
    }

    #[test]
    fn helpers_and_their_helpers_are_found_with_their_work() {
        let one = Conversation::new();
        let input = json!({ "name": "Looker", "subagent_type": "Explore" });
        one.says(&[
            said(json!([uses("c", "Agent", input)])),
            heard(json!([answers("c", "done")])),
        ]);
        let mut found = said(json!([text_of("Found"), uses("d", "Task", json!({}))]));
        found["effort"] = "high".into();
        found["message"]["usage"] = json!({ "input_tokens": 1000, "output_tokens": 500 });
        one.helper(
            "a",
            json!({ "toolUseId": "c", "spawnDepth": 1 }),
            &[heard("Look".into()), found],
        );
        let failed = json!({ "type": "tool_result", "tool_use_id": "d", "is_error": true });
        one.write(
            "one/subagents/more.jsonl",
            &[json!({ "type": "user", "isSidechain": true, "agentId": "a",
                        "message": { "content": [failed] } })],
        );
        let inner = json!({ "toolUseId": "d", "agentType": "Plan", "spawnDepth": 2 });
        one.helper("b", inner, &[said(json!([text_of("Deep")]))]);
        // Nobody in this conversation started it.
        let stray = json!({ "toolUseId": "x" });
        one.helper("s", stray, &[said(json!([text_of("stray")]))]);

        let want = [
            "c Running title=Looker",
            "c line=Looker · High · 1.5k tokens",
            "c asked Look",
            "c says Found",
            "c Task Running",
            "c Task Failed",
            "c Completed",
            "d Running title=Plan of=c",
            "d says Deep",
            "d Failed",
        ];
        assert_eq!(one.news(), want);
        let known = replay::read(&one.file(), "/w").unwrap().helpers;
        let known: Vec<_> = known.iter().map(|one| (&*one.task, &*one.id)).collect();
        assert_eq!(known, [("a", "c"), ("b", "d")]);
    }

    #[test]
    fn a_helper_ends_as_its_starter_heard_or_as_its_own_words_say() {
        let one = Conversation::new();
        let call = said(json!([uses("c", "Agent", json!({}))]));
        let start = [call, launched("c", "agentId: a (internal)")];
        let words = |records: &[Value]| {
            let note = json!({ "finished": true });
            one.helper("a", note, records);
            one.end()
        };

        one.says(&start);
        assert_eq!(words(&[said("Hm".into())]).as_deref(), Some("says Hm"));
        let mut last = said("Done".into());
        last["message"]["stop_reason"] = "end_turn".into();
        assert_eq!(words(&[last]).as_deref(), Some("Completed"));
        let stopped = heard("[Request interrupted by user]".into());
        assert_eq!(words(&[stopped]).as_deref(), Some("Canceled"));
        let hands_in = said(json!([uses("h", HANDBACK, json!({ "message": "Report" }))]));
        assert_eq!(
            words(std::slice::from_ref(&hands_in)).as_deref(),
            Some("says Report")
        );
        let delivered = [hands_in, heard(json!([answers("h", "ok")]))];
        assert_eq!(words(&delivered).as_deref(), Some("Completed"));

        // What the starter heard counts more, also after it woke the helper up.
        let wakes = said(json!([uses("m", "SendMessage", json!({ "to": "a" }))]));
        let heard = [told("a", "c", "failed"), wakes, told("a", "m", "stopped")];
        one.says(&[&start[..], &heard[..1]].concat());
        assert_eq!(one.end().as_deref(), Some("Failed"));
        one.says(&[&start[..], &heard].concat());
        assert_eq!(one.end().as_deref(), Some("Canceled"));
    }

    #[test]
    fn a_workflow_shows_the_work_of_all_its_agents_in_order() {
        let one = Conversation::new();
        one.says(&[
            said(json!([uses("w", "Workflow", json!({}))])),
            heard(json!([answers("w", "Started\nRun ID: wf_1.")])),
        ]);
        let at = |second: u32, mut record: Value| {
            record["timestamp"] = format!("2026-12-24T00:00:0{second}Z").into();
            record
        };
        let work = |name: &str, records: &[Value]| {
            one.write(
                &format!("one/subagents/workflows/wf_1/{name}.jsonl"),
                records,
            );
        };
        work("a", &[heard("code".into()), at(2, said("Second".into()))]);
        work("b", &[at(1, said("First".into()))]);
        let run = |status: &str, result: Value| {
            let run = json!({ "runId": "wf_1", "summary": "Steps", "status": status,
                              "totalTokens": 900, "result": result });
            one.write("one/workflows/wf_1.json", &[run]);
            one.news()
        };
        let want = [
            "w Running title=Workflow",
            "w asked Steps",
            "w says First",
            "w says Second",
            "w says 7",
            "w line=Workflow · 900 tokens",
            "w Completed",
        ];
        assert_eq!(run("completed", json!({ "answer": 7 })), want);
        let without: Vec<_> = want[..4].iter().chain(&want[5..6]).copied().collect();
        assert_eq!(
            run("running", "Second".into()),
            [without, vec!["w Failed"]].concat()
        );
    }

    #[test]
    fn notices_about_helpers_are_no_rows_and_those_for_them_are_theirs() {
        let one = Conversation::new();
        let input = json!({ "subagent_type": "Explore", "description": "Look around" });
        one.says(&[
            said(json!([uses("c", "Agent", input)])),
            told("b", "shell", "completed"),
            told("a", "c", "completed"),
            told("z", "other", "completed"),
        ]);
        let shell = said(json!([uses("shell", "Bash", json!({ "command": "ls" }))]));
        one.helper("a", json!({ "toolUseId": "c" }), &[shell]);
        let replay::Replayed {
            rows,
            subagents: changes,
            ..
        } = replay::read(&one.file(), "/w").unwrap();
        let calls: Vec<_> = rows
            .iter()
            .map(|row| match &row.item {
                Item::ToolCall(call) => &call.detail,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0]["subAgentType"], "Explore");
        assert_eq!(calls[0]["description"], "Look around");
        assert!(calls[1]["text"].as_str().unwrap().contains("other"));
        let Some(Change::Item { id, item, .. }) = changes.last() else {
            panic!("the notice is missing");
        };
        assert_eq!((&**id, item.kind()), ("c", "tool_call"));
    }
}
