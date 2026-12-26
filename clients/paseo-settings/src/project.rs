//! What `paseo.json` says about a project, as a form that a person fills in.
//!
//! [`Draft::of`] reads it and [`Draft::apply`] writes it. Whatever the form does not show is written
//! back as it was.

use serde_json::{Map, Number, Value};

use crate::number::trim;

type Object = Map<String, Value>;

/// `paseo.json` as a daemon read it.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub config: Value,
    /// None while there is no file.
    pub revision: Option<Revision>,
    /// Whether the setup differs from the one in the last commit, which new worktrees use.
    pub has_uncommitted_setup: bool,
}

/// Tells whether somebody else changed the file meanwhile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Revision {
    pub modified_ms: f64,
    pub size: f64,
}

/// Whether new worktrees run anything to get ready.
pub fn has_setup(config: &Value) -> bool {
    let is_command = |text: &str| !trim(text).is_empty();
    match config.get(WORKTREE).and_then(|own| own.get(SETUP)) {
        Some(Value::String(text)) => is_command(text),
        Some(Value::Array(all)) => all.iter().filter_map(Value::as_str).any(is_command),
        _ => false,
    }
}

/// Why the file can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadProblem {
    UnknownProject,
    /// It is no JSON, or not what Paseo expects.
    Invalid,
    Failed,
    /// The daemon did not answer, with what is known of that.
    Unanswered(String),
}

/// Why the file was not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveProblem {
    /// Somebody else changed it since it was read.
    Stale,
    Failed,
    /// Paseo tells nobody of these.
    Other,
}

/// Commands with one in each line, and how the file had them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Commands {
    pub text: String,
    kept_as: KeptAs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum KeptAs {
    Text,
    List,
    #[default]
    Nothing,
}

impl Commands {
    fn of(value: Option<&Value>) -> Self {
        match value {
            Some(Value::String(text)) => Self {
                text: text.clone(),
                kept_as: KeptAs::Text,
            },
            Some(Value::Array(lines)) => {
                let lines: Vec<_> = lines.iter().filter_map(Value::as_str).collect();
                Self {
                    text: lines.join("\n"),
                    kept_as: KeptAs::List,
                }
            }
            _ => Self::default(),
        }
    }

    /// Without the blank lines. None if there is no other.
    fn to_value(&self) -> Option<Value> {
        let lines = self.text.split('\n').filter(|line| !trim(line).is_empty());
        let lines: Vec<_> = lines.collect();
        match (self.kept_as, lines.as_slice()) {
            (_, []) => None,
            (KeptAs::Text, lines) => Some(lines.join("\n").into()),
            (KeptAs::Nothing, [line]) => Some((*line).into()),
            (KeptAs::List | KeptAs::Nothing, lines) => Some(lines.into()),
        }
    }

    pub fn is_blank(&self) -> bool {
        trim(&self.text).is_empty()
    }
}

/// Tells the scripts of a form apart, also those with the same name or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScriptId(pub u64);

/// Something to run in a workspace of the project.
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    pub id: ScriptId,
    pub name: String,
    pub command: Commands,
    /// Any text, though Paseo knows only [`SERVICE`].
    kind: String,
    port: String,
    /// All that the file said about it.
    entry: Object,
}

/// A script that Paseo keeps running, with a port of its own.
const SERVICE: &str = "service";

impl Script {
    fn new(id: ScriptId) -> Self {
        Self {
            id,
            name: String::new(),
            command: Commands::default(),
            kind: String::new(),
            port: String::new(),
            entry: Object::new(),
        }
    }

    fn of(id: ScriptId, name: &str, entry: &Value) -> Self {
        let port = match &entry["port"] {
            Value::Number(port) => written(port),
            Value::String(port) => port.clone(),
            _ => String::new(),
        };
        Self {
            id,
            name: name.into(),
            command: Commands::of(entry.get("command")),
            kind: entry["type"].as_str().unwrap_or_default().into(),
            port,
            entry: entry.as_object().cloned().unwrap_or_default(),
        }
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn port(&self) -> &str {
        &self.port
    }

    pub fn is_service(&self) -> bool {
        self.kind == SERVICE
    }

    pub fn set_service(&mut self, is_service: bool) {
        self.kind = if is_service { SERVICE } else { "" }.into();
    }

    pub fn lacks_name(&self) -> bool {
        trim(&self.name).is_empty()
    }

    pub fn lacks_command(&self) -> bool {
        self.command.is_blank()
    }

    /// What it is, its port and its first command, in one line.
    pub fn hint(&self) -> String {
        let mut parts = vec![];
        if !self.kind.is_empty() {
            parts.push(self.kind.clone());
        }
        if !self.port.is_empty() {
            parts.push(format!("port {}", self.port));
        }
        if !self.command.text.is_empty() {
            parts.push(self.command.text.split('\n').next().unwrap_or("").into());
        }
        parts.join(" · ")
    }

    fn is_blank(&self) -> bool {
        self.lacks_name()
            && self.lacks_command()
            && trim(&self.kind).is_empty()
            && trim(&self.port).is_empty()
    }

    fn to_entry(&self) -> Object {
        let mut entry = self.entry.clone();
        let kind = trim(&self.kind);
        set(&mut entry, "command", self.command.to_value());
        set(&mut entry, "type", (!kind.is_empty()).then(|| kind.into()));
        set(&mut entry, "port", read_port(&self.port));
        entry
    }
}

/// What Paseo has a model write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    BranchName,
    CommitMessage,
    PullRequest,
}

impl Prompt {
    pub const ALL: [Self; 3] = [Self::BranchName, Self::CommitMessage, Self::PullRequest];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BranchName => "branchName",
            Self::CommitMessage => "commitMessage",
            Self::PullRequest => "pullRequest",
        }
    }
}

/// The form, as far as the person has filled it in.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub setup: Commands,
    pub teardown: Commands,
    scripts: Vec<Script>,
    next_script: u64,
    prompts: [String; Prompt::ALL.len()],
    /// The file, as it was read.
    base: Object,
}

const WORKTREE: &str = "worktree";
const SETUP: &str = "setup";
const SCRIPTS: &str = "scripts";
const PROMPTS: &str = "metadataGeneration";
const INSTRUCTIONS: &str = "instructions";

impl Draft {
    /// A project without the file has an empty one.
    pub fn of(config: &Value) -> Self {
        let worktree = &config[WORKTREE];
        let mut entries: Vec<_> = config[SCRIPTS].as_object().into_iter().flatten().collect();
        entries.sort_by_key(|(name, _)| place(name));
        let ids = (0..).map(ScriptId);
        let scripts: Vec<_> = ids
            .zip(entries)
            .map(|(id, (name, entry))| Script::of(id, name, entry))
            .collect();
        Self {
            setup: Commands::of(worktree.get("setup")),
            teardown: Commands::of(worktree.get("teardown")),
            next_script: scripts.len() as u64,
            scripts,
            prompts: Prompt::ALL.map(|prompt| {
                let text = config[PROMPTS][prompt.as_str()][INSTRUCTIONS].as_str();
                text.unwrap_or_default().into()
            }),
            base: config.as_object().cloned().unwrap_or_default(),
        }
    }

    pub fn scripts(&self) -> &[Script] {
        &self.scripts
    }

    pub fn script(&self, id: ScriptId) -> Option<&Script> {
        self.scripts.iter().find(|script| script.id == id)
    }

    pub fn script_mut(&mut self, id: ScriptId) -> Option<&mut Script> {
        self.scripts.iter_mut().find(|script| script.id == id)
    }

    /// Adds one at the end, with nothing filled in.
    pub fn add_script(&mut self) -> ScriptId {
        let id = ScriptId(self.next_script);
        self.next_script += 1;
        self.scripts.push(Script::new(id));
        id
    }

    pub fn remove_script(&mut self, id: ScriptId) {
        self.scripts.retain(|script| script.id != id);
    }

    /// The person leaves the form of a script. One with nothing filled in goes.
    pub fn leave_script(&mut self, id: ScriptId) {
        self.scripts
            .retain(|script| script.id != id || !script.is_blank());
    }

    pub fn prompt(&self, prompt: Prompt) -> &str {
        &self.prompts[prompt as usize]
    }

    pub fn set_prompt(&mut self, prompt: Prompt, text: String) {
        self.prompts[prompt as usize] = text;
    }

    /// Every script needs a name and a command.
    pub fn can_save(&self) -> bool {
        let lacks = |script: &Script| script.lacks_name() || script.lacks_command();
        !self.scripts.iter().any(lacks)
    }

    /// The whole file with what the form says.
    pub fn apply(&self) -> Value {
        let mut worktree = object(&self.base, WORKTREE);
        set(&mut worktree, "setup", self.setup.to_value());
        set(&mut worktree, "teardown", self.teardown.to_value());

        // Of two with the same name, the later one stays, in the place of the first.
        let mut scripts = Object::new();
        for script in &self.scripts {
            let name = trim(&script.name);
            if !name.is_empty() {
                scripts.insert(name.into(), script.to_entry().into());
            }
        }
        let mut entries: Vec<_> = scripts.into_iter().collect();
        entries.sort_by_key(|(name, _)| place(name));
        let scripts = entries.into_iter().collect();

        let mut prompts = object(&self.base, PROMPTS);
        for prompt in Prompt::ALL {
            let (key, text) = (prompt.as_str(), self.prompt(prompt));
            let mut entry = object(&prompts, key);
            let text = (!trim(text).is_empty()).then(|| text.into());
            set(&mut entry, INSTRUCTIONS, text);
            set(&mut prompts, key, filled(entry));
        }

        let mut config = self.base.clone();
        set(&mut config, WORKTREE, filled(worktree));
        set(&mut config, SCRIPTS, filled(scripts));
        set(&mut config, PROMPTS, filled(prompts));
        config.into()
    }
}

fn object(of: &Object, key: &str) -> Object {
    of.get(key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn filled(object: Object) -> Option<Value> {
    (!object.is_empty()).then(|| object.into())
}

/// The other keys stay where they are.
fn set(object: &mut Object, key: &str, value: Option<Value>) {
    match value {
        Some(value) => {
            object.insert(key.into(), value);
        }
        None => {
            object.shift_remove(key);
        }
    }
}

/// JavaScript puts keys that are whole numbers before the others.
fn place(key: &str) -> (bool, Option<u32>) {
    let number = key.parse::<u32>().ok();
    let number = number.filter(|number| *number != u32::MAX && number.to_string() == key);
    (number.is_none(), number)
}

/// A number as JavaScript writes it, for all that a port can be.
fn written(number: &Number) -> String {
    match number.as_f64() {
        Some(whole) if whole.fract() == 0. && whole.abs() < 1e21 => format!("{whole:.0}"),
        // It leaves out the plus sign.
        Some(large) if large.abs() >= 1e21 => format!("{large:e}").replacen('e', "e+", 1),
        _ => number.to_string(),
    }
}

fn read_port(text: &str) -> Option<Value> {
    let text = trim(text);
    if text.is_empty() {
        return None;
    }
    let is_number = text.bytes().all(|digit| digit.is_ascii_digit());
    let number = is_number.then(|| text.parse::<f64>().ok()).flatten();
    match number.filter(|number| number.is_finite()) {
        Some(number) if number < 9e15 => Some((number as u64).into()),
        Some(number) => Some(number.into()),
        None => Some(text.into()),
    }
}
