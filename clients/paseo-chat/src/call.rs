//! What a tool call says about itself, closed and open.

use paseo_client::chat::{Thought, ToolCall, ToolStatus};
use paseo_protocol::{
    AgentPermissionRequestPayloadDetail as Detail, AgentPermissionRequestPayloadDetailEdit as Edit,
    AgentPermissionRequestPayloadDetailPlainTextIcon as Icon,
    AgentPermissionRequestPayloadDetailSearch as Search,
    AgentPermissionRequestPayloadDetailUnknown as Unknown,
    AgentPermissionRequestPayloadDetailUnknownInput as Known, Number,
};

use serde_json::Value;

use crate::json::{says_something, spelled};
use crate::paseo_tools;
use crate::work::capitalized;

/// What a tool call shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Told {
    pub label: String,
    /// What stands after the label, such as a command.
    pub about: Option<String>,
    pub sign: Sign,
    pub is_running: bool,
    pub has_failed: bool,
    /// Its details did not come yet.
    pub is_waiting: bool,
    /// There is something to open.
    pub opens: bool,
    /// A file that can be shown beside the chat.
    pub file: Option<String>,
    pub sections: Vec<Section>,
}

/// The picture of a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sign {
    Wrench,
    Terminal,
    Eye,
    Pencil,
    Magnifier,
    Robot,
    Sparkles,
    Brain,
    Microphone,
    Paseo,
}

/// A part of what an open call shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Section {
    Command {
        command: String,
        output: Option<String>,
    },
    Change(Box<Edit>),
    File {
        text: String,
        path: String,
        /// The number of its first line, if lines have numbers.
        first_line: Option<Number>,
    },
    /// Text with the letters of code.
    Code(String),
    /// The same without a frame around it.
    Lines(String),
    Text(String),
    /// What went into a tool that is not known here, or came out of it.
    Value {
        title: &'static str,
        text: String,
    },
    Prose {
        title: &'static str,
        text: String,
    },
    Fields {
        title: &'static str,
        fields: Vec<(String, String)>,
    },
    /// There is no text to show, but no need to say so.
    Blank,
    Error(String),
}

/// How it went on with a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Approved,
    Rejected,
    Canceled,
}

/// Where the agent of a call works, and whom the call is about.
#[derive(Debug, Clone, Copy, Default)]
pub struct Place<'a> {
    pub folder: Option<&'a str>,
    /// The title of the agent with the ID that [`target`] gives.
    pub agent: Option<&'a str>,
}

/// The ID of the agent that a call is about, if it is a call of one of Paseo's tools.
#[must_use]
pub fn target(call: &ToolCall) -> Option<String> {
    let Detail::Unknown(detail) = &call.detail else {
        return None;
    };
    let input = value(&detail.input);
    paseo_tools::label(call, &input, None)?;
    paseo_tools::target(&input).map(String::from)
}

#[must_use]
pub fn tell(call: &ToolCall, place: Place) -> Told {
    let error = match &call.status {
        ToolStatus::Failed(error) => serde_json::to_value(error).unwrap_or_default(),
        _ => Value::Null,
    };
    let is_running = call.status == ToolStatus::Running;
    let (label, about) = label(call, place);
    let has_details = has_details(&call.detail);
    let says_more = !matches!(call.detail, Detail::WorktreeSetup(_) | Detail::SubAgent(_));
    let is_waiting = is_running && !has_details && says_more;
    let mut sections = sections(call);
    let error_text = error_text(&error).filter(|text| !text.is_empty());
    sections.extend(error_text.map(Section::Error));
    Told {
        label,
        about: about.filter(|about| !about.is_empty()),
        sign: sign(call),
        is_running,
        has_failed: matches!(call.status, ToolStatus::Failed(_)),
        is_waiting,
        opens: is_truthy(&error) || has_details || is_waiting,
        file: file(&call.detail),
        sections,
    }
}

/// A thought shows as a tool call does.
#[must_use]
pub fn thinking(thought: &Thought) -> Told {
    let text = thought.text.trim_end();
    let has_text = !text.is_empty();
    Told {
        label: "Thinking".into(),
        about: None,
        sign: Sign::Brain,
        is_running: thought.is_streaming,
        has_failed: false,
        is_waiting: thought.is_streaming && !has_text,
        opens: thought.is_streaming || has_text,
        file: None,
        sections: vec![Section::Text(text.into())],
    }
}

/// What the agent said aloud, which shows as a message.
#[must_use]
pub fn spoken(call: &ToolCall) -> Option<String> {
    let Detail::Unknown(detail) = &call.detail else {
        return None;
    };
    match value(&detail.input) {
        Value::String(text) if call.name == "speak" && !text.trim().is_empty() => Some(text),
        _ => None,
    }
}

/// `None` if the call is no plan, or is over without an answer.
#[must_use]
pub fn outcome(call: &ToolCall) -> Option<Outcome> {
    if !matches!(call.detail, Detail::Plan(_)) {
        return None;
    }
    let approved = call.metadata.as_ref().and_then(|all| all.get("approved"));
    match (&call.status, approved.and_then(Value::as_bool)) {
        (ToolStatus::Canceled, _) => Some(Outcome::Canceled),
        (_, Some(false)) => Some(Outcome::Rejected),
        (_, Some(true)) => Some(Outcome::Approved),
        (ToolStatus::Running, None) => Some(Outcome::Pending),
        _ => None,
    }
}

fn value(known: &Known) -> Value {
    serde_json::to_value(known).unwrap_or_default()
}

fn label(call: &ToolCall, place: Place) -> (String, Option<String>) {
    if let Detail::Unknown(detail) = &call.detail
        && let Some((label, about)) = paseo_tools::label(call, &value(&detail.input), place.agent)
    {
        return (label.into_owned(), about);
    }
    let (label, about) = by_detail(&call.detail, place.folder);
    let name = call.name.trim().to_lowercase();
    let is_unknown = matches!(call.detail, Detail::Unknown(_));
    match &*name {
        "task" if is_unknown => {
            let metadata = call.metadata.as_ref();
            let activity = metadata.and_then(|all| all.get("subAgentActivity")?.as_str());
            ("Task".into(), activity.map(String::from))
        }
        "thinking" if is_unknown => ("Thinking".into(), about),
        "terminal" => ("Terminal".into(), about),
        _ => (label.unwrap_or_else(|| tool_name(call)), about),
    }
}

fn by_detail(detail: &Detail, folder: Option<&str>) -> (Option<String>, Option<String>) {
    let (label, about) = match detail {
        Detail::Shell(shell) => ("Shell", Some(shell.command.clone())),
        Detail::Read(read) => ("Read", Some(inside(&read.file_path, folder))),
        Detail::Edit(edit) => ("Edit", Some(inside(&edit.file_path, folder))),
        Detail::Write(write) => ("Write", Some(inside(&write.file_path, folder))),
        Detail::Search(search) => ("Search", Some(search.query.clone())),
        Detail::Fetch(fetch) => ("Fetch", Some(fetch.url.clone())),
        Detail::WorktreeSetup(setup) => ("Worktree setup", Some(setup.branch_name.clone())),
        Detail::SubAgent(agent) => {
            let kind = agent.sub_agent_type.as_deref();
            let kind = kind.filter(|kind| !kind.is_empty()).unwrap_or("Task");
            (kind, agent.description.clone())
        }
        Detail::Plan(_) => ("Plan", None),
        Detail::PlainText(plain) => return (None, plain.label.clone()),
        Detail::Unknown(_) => return (None, None),
    };
    (Some(label.into()), about)
}

/// A path as seen from the folder that the agent works in.
fn inside(path: &str, folder: Option<&str>) -> String {
    let Some(folder) = folder.filter(|folder| !folder.is_empty() && !path.is_empty()) else {
        return path.into();
    };
    let folder = folder.replace('\\', "/");
    let folder = folder.trim_end_matches('/');
    let slashed = path.replace('\\', "/");
    match slashed.strip_prefix(folder) {
        Some("") => ".".into(),
        Some(rest) if rest.starts_with('/') => rest[1..].into(),
        _ => path.into(),
    }
}

/// The name of a tool that nothing else is known of.
fn tool_name(call: &ToolCall) -> String {
    // Speaking is the same with every provider.
    if let Some(mcp) = &call.mcp
        && !paseo_tools::is_speak(&mcp.tool.trim().to_lowercase())
    {
        return format!("{}.{}", mcp.server, mcp.tool);
    }
    let name = call.name.trim();
    if name.is_empty() {
        return call.name.clone();
    }
    if name.contains([':', '.', '/']) || name.contains("__") {
        return name.into();
    }
    let words = name.split(['_', '-', ' ']).filter(|word| !word.is_empty());
    let words: Vec<_> = words.collect();
    capitalized(&words.join(" ").to_lowercase())
}

fn error_text(error: &Value) -> Option<String> {
    match error {
        Value::Null => None,
        Value::Object(fields) => Some(match fields.get("content") {
            Some(Value::String(text)) => text.clone(),
            _ => spelled(error),
        }),
        other => Some(spelled(other)),
    }
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Number(number) => number.as_f64() != Some(0.),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

fn sign(call: &ToolCall) -> Sign {
    if let Detail::PlainText(plain) = &call.detail
        && let Some(icon) = plain.icon
    {
        return match icon {
            Icon::Wrench => Sign::Wrench,
            Icon::SquareTerminal => Sign::Terminal,
            Icon::Eye => Sign::Eye,
            Icon::Pencil => Sign::Pencil,
            Icon::Search => Sign::Magnifier,
            Icon::Bot => Sign::Robot,
            Icon::Sparkles => Sign::Sparkles,
            Icon::Brain => Sign::Brain,
            Icon::MicVocal => Sign::Microphone,
        };
    }
    let name = call.name.trim().to_lowercase();
    match (&*name, &call.detail) {
        ("thinking", Detail::Unknown(_)) => Sign::Brain,
        ("speak", _) => Sign::Microphone,
        _ if paseo_tools::has_sign(&name, call.mcp.as_ref()) => Sign::Paseo,
        ("task", _) | (_, Detail::SubAgent(_)) => Sign::Robot,
        (_, Detail::Shell(_) | Detail::WorktreeSetup(_)) => Sign::Terminal,
        (_, Detail::Read(_)) => Sign::Eye,
        (_, Detail::Edit(_) | Detail::Write(_)) => Sign::Pencil,
        (_, Detail::Search(_) | Detail::Fetch(_)) => Sign::Magnifier,
        (_, Detail::Plan(_)) => Sign::Brain,
        (_, Detail::PlainText(_) | Detail::Unknown(_)) => Sign::Wrench,
    }
}

fn has_details(detail: &Detail) -> bool {
    let is_there = |text: &Option<String>| text.as_ref().is_some_and(|text| !text.is_empty());
    match detail {
        Detail::Shell(shell) => !shell.command.trim().is_empty() || is_there(&shell.output),
        Detail::Read(read) => !read.file_path.is_empty() || is_there(&read.content),
        Detail::Write(write) => !write.file_path.is_empty() || is_there(&write.content),
        Detail::Edit(edit) => {
            let texts = [&edit.unified_diff, &edit.old_string, &edit.new_string];
            !edit.file_path.is_empty() || texts.into_iter().any(is_there)
        }
        Detail::Search(search) => !search.query.trim().is_empty() || !found(search).is_empty(),
        Detail::Fetch(fetch) => {
            !fetch.url.is_empty() || is_there(&fetch.result) || is_there(&fetch.code_text)
        }
        Detail::PlainText(plain) => is_there(&plain.label) || is_there(&plain.text),
        Detail::Plan(plan) => !plan.text.trim().is_empty(),
        Detail::Unknown(unknown) => {
            says_something(&value(&unknown.input)) || says_something(&value(&unknown.output))
        }
        // What an agent of an agent does shows elsewhere.
        Detail::WorktreeSetup(_) | Detail::SubAgent(_) => false,
    }
}

fn sections(call: &ToolCall) -> Vec<Section> {
    let there = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    match &call.detail {
        Detail::Shell(shell) => {
            let output = shell.output.as_deref().unwrap_or_default();
            let output = output.trim_start_matches('\n');
            vec![Section::Command {
                command: shell.command.trim_end_matches('\n').into(),
                output: (!output.is_empty()).then(|| output.into()),
            }]
        }
        Detail::Edit(edit) => vec![Section::Change(edit.clone())],
        Detail::Write(write) => {
            vec![
                there(&write.content).map_or(Section::Blank, |text| Section::File {
                    text,
                    path: write.file_path.clone(),
                    first_line: None,
                }),
            ]
        }
        Detail::Read(read) => {
            let text = there(&read.content);
            let file = text.map(|text| Section::File {
                text,
                path: read.file_path.clone(),
                first_line: Some(read.offset.unwrap_or(Number(1.))),
            });
            file.into_iter().collect()
        }
        Detail::Search(search) => match found(search) {
            found if found.is_empty() && !search.query.is_empty() => {
                vec![Section::Text(search.query.clone())]
            }
            found => found,
        },
        Detail::Fetch(fetch) => vec![Section::Code(match there(&fetch.result) {
            Some(result) => format!("{}\n\n{result}", fetch.url),
            None => fetch.url.clone(),
        })],
        Detail::PlainText(plain) => there(&plain.text).map(Section::Text).into_iter().collect(),
        Detail::Unknown(unknown) => by_values(call, unknown),
        Detail::WorktreeSetup(_) | Detail::SubAgent(_) | Detail::Plan(_) => vec![],
    }
}

/// What a search says besides what it looked for.
fn found(search: &Search) -> Vec<Section> {
    let content = search.content.clone().filter(|text| !text.is_empty());
    let files = search.file_paths.as_deref().unwrap_or_default();
    let pages = search.web_results.as_deref().unwrap_or_default();
    let pages: Vec<_> = pages
        .iter()
        .map(|page| format!("{}\n{}", page.title, page.url))
        .collect();
    let notes = search.annotations.as_deref().unwrap_or_default();
    let lines = |texts: &[String], between| {
        (!texts.is_empty()).then(|| Section::Lines(texts.join(between)))
    };
    let mut found: Vec<_> = content.map(Section::Code).into_iter().collect();
    found.extend(lines(files, "\n"));
    found.extend(lines(&pages, "\n\n"));
    found.extend(lines(notes, "\n\n"));
    found
}

fn by_values(call: &ToolCall, unknown: &Unknown) -> Vec<Section> {
    let (input, output) = (value(&unknown.input), value(&unknown.output));
    if let Some(sections) = paseo_tools::sections(call, &input, &output) {
        return sections;
    }
    if let (Value::String(text), Value::Null) = (&input, &output) {
        return vec![Section::Text(text.clone())];
    }
    let values = [("Input", input), ("Output", output)].into_iter();
    values
        .filter(|(_, value)| says_something(value))
        .map(|(title, value)| Section::Value {
            title,
            text: spelled(&value),
        })
        .collect()
}

/// The last word of a simple command that shows a file, and the file of other calls.
fn file(detail: &Detail) -> Option<String> {
    let path = match detail {
        Detail::Read(read) => &read.file_path,
        Detail::Edit(edit) => &edit.file_path,
        Detail::Write(write) => &write.file_path,
        Detail::Shell(shell) => return shown_by(&shell.command).map(String::from),
        _ => return None,
    };
    (!path.is_empty()).then(|| path.clone())
}

fn shown_by(command: &str) -> Option<&str> {
    const COMMANDS: [&str; 19] = [
        "cat",
        "bat",
        "less",
        "more",
        "head",
        "tail",
        "wc",
        "nl",
        "tac",
        "od",
        "xxd",
        "file",
        "stat",
        "column",
        "md5",
        "md5sum",
        "sha1sum",
        "sha256sum",
        "shasum",
    ];
    if command.contains(['|', '>', '<', '&', ';', '`', '$', '(', ')']) {
        return None;
    }
    let words: Vec<_> = command.split_whitespace().collect();
    let (first, rest) = words.split_first()?;
    let (last, before) = rest.split_last()?;
    if !COMMANDS.contains(first) || last.starts_with('-') {
        return None;
    }
    let is_flag = |word: &str| {
        let letter = word.strip_prefix('-');
        letter.is_some_and(|letter| {
            letter.len() == 1 && letter.starts_with(|char: char| char.is_ascii_alphabetic())
        })
    };
    // A word before the file can be a flag, or belong to a short one, as in `head -n 5 file`.
    let fits = match before {
        [] => true,
        [.., one] if one.starts_with('-') => true,
        [.., flag, _] => is_flag(flag),
        [_] => false,
    };
    fits.then_some(*last)
}
