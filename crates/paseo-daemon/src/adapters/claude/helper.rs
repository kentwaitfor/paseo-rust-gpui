//! The process that runs Anthropic's Agent SDK, which only exists for Node and Python. The SDK
//! starts the user's own `claude`, one for each conversation. The SDK is loaded once for all of them,
//! as in Paseo.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use rustix::process::Pid;
use serde_json::{Map, Value, json};
use tokio::process::Command;
use tokio::sync::mpsc;

use crate::adapters::child::{ProcessGroup, Refusal, lock};
use crate::adapters::program::{self, Language, Launch, Line, Program};
use crate::adapters::starting::output_of;
use crate::providers::ProviderError;

const HELPER: &str = "claude-helper";
/// Claude Code reads the project and starts its MCP servers before it answers.
const OPEN_LIMIT: Duration = Duration::from_secs(90);
const ANSWER_LIMIT: Duration = Duration::from_secs(30);
/// There can be many files.
const REWIND_LIMIT: Duration = Duration::from_secs(300);
/// After this the conversation is closed instead, which stops Claude for sure.
const INTERRUPT_LIMIT: Duration = Duration::from_secs(5);
const END_LIMIT: Duration = Duration::from_secs(3);
/// The helper says why Claude Code did not start before it refuses.
const REASON_LIMIT: Duration = Duration::from_secs(1);

/// What the daemon must not pass on: they are about the program that started the daemon, which may
/// be Claude Code itself. The SDK sets its own.
const INHERITED: [&str; 2] = ["CLAUDE_CODE_ENTRYPOINT", "CLAUDE_AGENT_SDK_VERSION"];

/// What the helper says by itself about one conversation.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// One of the SDK's messages.
    Message(Value),
    Asked {
        id: String,
        tool: String,
        input: Value,
        options: Value,
    },
    Withdrawn(String),
    /// How hard one of Claude's own helpers thinks, with the id of its task.
    Thinks {
        helper: String,
        effort: String,
    },
    /// A turn is about to end, and Claude Code has so many timers that wake it up. `None` if it
    /// does not tell.
    Stops {
        timers: Option<u64>,
    },
    /// Claude Code ended.
    Finished {
        error: Option<String>,
        /// The last lines that Claude Code wrote for people.
        words: String,
    },
    /// The helper ended, and all conversations with it. Always the last message.
    Ended(String),
}

/// What the helper says, with the number of the conversation.
enum Said {
    /// Claude Code runs as this process, which leads a group of its own.
    Started(u64, Pid),
    /// Claude Code wrote this for people.
    Wrote(u64, String),
    News(u64, Incoming),
    Ended(String),
}

/// The process with the SDK. It starts with the first conversation, and again if it ended.
#[derive(Clone, Default)]
pub struct SharedHelper(Arc<tokio::sync::Mutex<Option<Arc<Process>>>>);

struct Process {
    program: Program,
    listeners: Arc<Mutex<Listeners>>,
    /// The number of the last conversation.
    last: AtomicU64,
}

/// Those who have a conversation, by its number.
type Listeners = HashMap<u64, Listener>;

struct Listener {
    news: mpsc::UnboundedSender<Incoming>,
    claude: Arc<OnceLock<ProcessGroup>>,
}

/// One conversation. Dropping it ends its `claude` and everything that this started.
pub struct Helper {
    process: Arc<Process>,
    number: u64,
    /// Not known until Claude Code runs.
    claude: Arc<OnceLock<ProcessGroup>>,
    is_closed: AtomicBool,
}

/// Where the helper is: with the daemon in its package, or in the source while the daemon is being
/// developed.
fn folder() -> Option<PathBuf> {
    let packaged = std::env::current_exe()
        .ok()
        .and_then(|program| packaged(&program));
    packaged.or_else(|| {
        cfg!(debug_assertions).then(|| [env!("CARGO_MANIFEST_DIR"), HELPER].iter().collect())
    })
}

/// Beside the daemon. In an app for macOS only programs are there, and the rest is in `Resources`.
fn packaged(daemon: &Path) -> Option<PathBuf> {
    let programs = daemon.parent()?;
    let beside = programs.join(HELPER);
    if beside.is_dir() {
        return Some(beside);
    }
    let resources = programs
        .ends_with("Contents/MacOS")
        .then(|| programs.with_file_name("Resources").join(HELPER))?;
    resources.is_dir().then_some(resources)
}

/// The Node that came with the daemon, or else the one that the user has.
fn node() -> Command {
    let own = std::env::current_exe()
        .ok()
        .and_then(|daemon| own_node(&daemon));
    program::command(own.unwrap_or_else(|| "node".into()))
}

fn own_node(daemon: &Path) -> Option<PathBuf> {
    let beside = daemon.with_file_name("node");
    program::can_run(&beside).then_some(beside)
}

/// Copies a saved conversation up to a message, and that one too. Gives the id of the copy, which
/// is beside the original.
pub async fn fork(file: &Path, session: &str, last: &str) -> Result<String, ProviderError> {
    let folder = folder().ok_or_else(|| ProviderError("Claude's helper is missing".into()))?;
    let mut command = node();
    command.arg(folder.join("fork.mjs")).arg(file);
    let copying = output_of(command.args([session, last]).kill_on_drop(true));
    let copied = tokio::time::timeout(REWIND_LIMIT, copying).await;
    let copied = copied.map_err(|_| ProviderError("Claude did not answer in time".into()))?;
    let copied = program::installed("Claude's helper", copied)?
        .ok_or_else(|| ProviderError("Claude needs Node.js, which is not installed".into()))?;
    let id = String::from_utf8_lossy(&copied.stdout).trim().to_owned();
    if copied.status.success() && !id.is_empty() {
        return Ok(id);
    }
    let why = String::from_utf8_lossy(&copied.stderr).trim().to_owned();
    Err(ProviderError(why))
}

/// Why there is no helper.
pub enum Unopened {
    /// Claude Code started and ended again. With its last lines for people.
    Ended {
        error: String,
        words: String,
    },
    Other(ProviderError),
}

impl From<ProviderError> for Unopened {
    fn from(error: ProviderError) -> Self {
        Self::Other(error)
    }
}

impl SharedHelper {
    async fn process(&self) -> Result<Arc<Process>, ProviderError> {
        let mut shared = self.0.lock().await;
        if let Some(process) = &*shared
            && !process.program.has_ended()
        {
            return Ok(Arc::clone(process));
        }
        let process = Arc::new(Process::start()?);
        *shared = Some(Arc::clone(&process));
        Ok(process)
    }

    /// Opens a conversation. `launch` is for `claude`. With the options for the SDK, and settings for Claude Code or `null`.
    pub async fn open(
        &self,
        launch: &Launch,
        options: &Value,
        flags: &Value,
    ) -> Result<(Helper, mpsc::UnboundedReceiver<Incoming>), Unopened> {
        let (helper, mut incoming) = self.process().await?.enter();
        let mut environment = launch.environment.clone();
        environment.retain(|name, _| !INHERITED.contains(&name.as_str()));
        let with = json!({
            "options": options,
            "flags": flags,
            "arguments": launch.arguments,
            "environment": environment,
        });
        let Err(refused) = helper.ask(OPEN_LIMIT, "open", with).await else {
            return Ok((helper, incoming));
        };
        // The reason was sent before the answer, but it can still be on its way.
        let reason = async {
            while let Some(news) = incoming.recv().await {
                if let Incoming::Finished { error, words } = news {
                    let error = error.unwrap_or_default();
                    return Some(Unopened::Ended { error, words });
                }
            }
            None
        };
        let reason = tokio::time::timeout(REASON_LIMIT, reason).await;
        Err(reason.ok().flatten().unwrap_or(refused.into()))
    }
}

impl Process {
    fn start() -> Result<Self, ProviderError> {
        let folder = folder().ok_or_else(|| ProviderError("Claude's helper is missing".into()))?;
        let mut command = node();
        for name in INHERITED {
            command.env_remove(name);
        }
        command
            // They are for whoever writes such a program. Its last words are for the user.
            .arg("--no-warnings")
            .arg(folder.join("helper.mjs"))
            // Each conversation has a folder of its own.
            .current_dir("/")
            // Without this Claude Code does not say when a turn that nobody asked for is over.
            .env("CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS", "1");
        let language = Language {
            name: "Claude's helper",
            read,
            ended: |end| Said::Ended(end.to_string()),
            lost: |_| Refusal::Ended,
        };
        let (program, said) = Program::start(command, language)?
            .ok_or_else(|| ProviderError("Claude needs Node.js, which is not installed".into()))?;
        let listeners = Arc::default();
        tokio::spawn(hand_out(said, Arc::clone(&listeners)));
        Ok(Self {
            program,
            listeners,
            last: AtomicU64::new(0),
        })
    }

    fn enter(self: Arc<Self>) -> (Helper, mpsc::UnboundedReceiver<Incoming>) {
        let (news, incoming) = mpsc::unbounded_channel();
        let number = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let claude = Arc::default();
        let listener = Listener {
            news,
            claude: Arc::clone(&claude),
        };
        lock(&self.listeners).insert(number, listener);
        let helper = Helper {
            process: self,
            number,
            claude,
            is_closed: AtomicBool::new(false),
        };
        (helper, incoming)
    }
}

/// Gives each conversation what is about it. None of them can hold up the others here.
async fn hand_out(mut said: mpsc::UnboundedReceiver<Said>, listeners: Arc<Mutex<Listeners>>) {
    while let Some(said) = said.recv().await {
        match said {
            Said::News(number, news) => {
                if let Some(listener) = lock(&listeners).get(&number) {
                    // Nobody listens any more if the agent closed.
                    drop(listener.news.send(news));
                }
            }
            Said::Started(number, process) => {
                let group = ProcessGroup::new(process);
                let unwanted = match lock(&listeners).get(&number) {
                    Some(listener) => listener.claude.set(group).err(),
                    None => Some(group),
                };
                // It was closed before Claude Code ran.
                if let Some(group) = unwanted {
                    tokio::task::spawn_blocking(move || group.kill());
                }
            }
            Said::Wrote(number, text) => {
                tracing::debug!(conversation = number, text, "Claude Code wrote");
            }
            Said::Ended(why) => {
                for (_, listener) in lock(&listeners).drain() {
                    drop(listener.news.send(Incoming::Ended(why.clone())));
                }
            }
        }
    }
}

impl Helper {
    fn request(&self, id: u64, name: &str, with: Value) -> Value {
        let mut request = json!({ "id": id, "conversation": self.number, "command": name });
        if let (Some(request), Value::Object(with)) = (request.as_object_mut(), with) {
            request.extend(with);
        }
        request
    }

    async fn ask(&self, limit: Duration, name: &str, with: Value) -> Result<Value, ProviderError> {
        let request = |id| self.request(id, name, with);
        let answer = self.process.program.ask(limit, request).await;
        answer.map_err(|refusal| {
            ProviderError(match refusal {
                // The SDK has its own words for a conversation that was closed meanwhile.
                Refusal::Refused { .. } if self.is_closed.load(Ordering::Acquire) => {
                    "Claude ended".into()
                }
                Refusal::Refused { message, .. } => message,
                Refusal::Ended | Refusal::Lost(_) => "Claude ended".into(),
                Refusal::TimedOut => "Claude did not answer in time".into(),
            })
        })
    }

    /// `soon` adds the message to the running turn.
    pub async fn prompt(&self, id: &str, content: Value, soon: bool) -> Result<(), ProviderError> {
        let mut message = json!({ "uuid": id, "content": content });
        if soon {
            message["priority"] = "next".into();
        }
        self.ask(ANSWER_LIMIT, "prompt", message).await?;
        Ok(())
    }

    pub async fn set_mode(&self, mode: &str) -> Result<(), ProviderError> {
        let mode = json!({ "mode": mode });
        self.ask(ANSWER_LIMIT, "set_mode", mode).await?;
        Ok(())
    }

    /// `None` goes back to the model that Claude Code would choose. Claude Code asks for a word
    /// from the model first, so this fails if the user cannot use it.
    pub async fn set_model(&self, model: Option<&str>) -> Result<(), ProviderError> {
        let model = json!({ "model": model });
        self.ask(ANSWER_LIMIT, "set_model", model).await?;
        Ok(())
    }

    /// Changes settings of Claude Code for this conversation only.
    pub async fn set_flags(&self, flags: Map<String, Value>) -> Result<(), ProviderError> {
        let flags = json!({ "flags": flags });
        self.ask(ANSWER_LIMIT, "set_flags", flags).await?;
        Ok(())
    }

    pub async fn reply(&self, request: &str, reply: Value) -> Result<(), ProviderError> {
        let reply = json!({ "request": request, "reply": reply });
        self.ask(ANSWER_LIMIT, "permission", reply).await?;
        Ok(())
    }

    /// Asks Claude Code to stop one thing in the background.
    pub async fn stop_task(&self, limit: Duration, task: &str) -> Result<(), ProviderError> {
        let task = json!({ "task": task });
        self.ask(limit, "stop_task", task).await?;
        Ok(())
    }

    /// Takes the user's files back to what they were when Claude Code got a message. This changes
    /// and deletes files. The answer tells whether Claude Code could.
    pub async fn rewind_files(&self, message: &str) -> Result<Value, ProviderError> {
        let message = json!({ "message": message });
        self.ask(REWIND_LIMIT, "rewind_files", message).await
    }

    /// The SDK's list of commands and skills.
    pub async fn commands(&self) -> Result<Value, ProviderError> {
        self.ask(ANSWER_LIMIT, "commands", json!({})).await
    }

    /// Stops the turn, and takes back the messages that Claude has not read. `false` if Claude may still begin a message that was sent before.
    pub async fn interrupt(&self, unread: &[String]) -> bool {
        let unread = json!({ "unread": unread });
        match self.ask(INTERRUPT_LIMIT, "interrupt", unread).await {
            Ok(receipt) => receipt["still_queued"]
                .as_array()
                .is_none_or(|queued| queued.is_empty()),
            Err(error) => {
                tracing::warn!(%error, "Claude did not stop");
                false
            }
        }
    }

    /// Nobody hears of the conversation any more. `false` if it was closed already.
    fn leave(&self) -> bool {
        lock(&self.process.listeners).remove(&self.number);
        !self.is_closed.swap(true, Ordering::AcqRel)
    }

    /// Makes Claude Code save and end. What is left after a while is ended by force.
    pub async fn close(&self) {
        let claude = Arc::clone(&self.claude);
        // `ps` takes a moment.
        let noted = tokio::task::spawn_blocking(move || {
            if let Some(claude) = claude.get() {
                claude.note_descendants();
            }
        });
        if let Err(error) = noted.await {
            tracing::error!(%error, "Claude's commands were not looked up");
        }
        if self.leave() {
            let process = Arc::clone(&self.process);
            let request = self.request(0, "close", Value::Null);
            tokio::spawn(async move {
                let request = |id: u64| {
                    let mut request = request;
                    request["id"] = id.into();
                    request
                };
                let closed = process.program.ask(ANSWER_LIMIT, request).await;
                if closed == Err(Refusal::TimedOut) {
                    // It would hold up every other conversation too. They can all be opened again.
                    tracing::error!("Claude's helper does not answer and is ended");
                    tokio::task::spawn_blocking(move || process.program.kill());
                }
            });
        }
        if let Some(claude) = self.claude.get() {
            claude.wait_until_gone(END_LIMIT).await;
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        if self.leave() {
            // Nobody waits for an answer with this number, and the helper may be gone.
            let request = self.request(0, "close", Value::Null);
            drop(self.process.program.send(&request));
        }
        if let Some(claude) = self.claude.get() {
            claude.kill();
        }
    }
}

fn read(mut message: Value) -> Line<Said> {
    if let Some(id) = message["reply"].as_u64() {
        let answer = match message["ok"] == true {
            true => Ok(message["result"].take()),
            false => Err(Refusal::Refused {
                code: 0,
                message: message["error"].as_str().unwrap_or_default().into(),
            }),
        };
        return Line::Reply(id, answer);
    }
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let Some(number) = message["conversation"].as_u64() else {
        return Line::Unknown;
    };
    let news = match message["event"].as_str() {
        Some("started") => {
            let process = message["process"]
                .as_i64()
                .and_then(|id| id.try_into().ok());
            return match process.and_then(Pid::from_raw) {
                Some(process) => Line::News(Said::Started(number, process)),
                None => Line::Unknown,
            };
        }
        Some("wrote") => return Line::News(Said::Wrote(number, text(&message["text"]))),
        Some("message") => Incoming::Message(message["message"].take()),
        Some("asked") => Incoming::Asked {
            id: text(&message["request"]),
            tool: text(&message["tool"]),
            input: message["input"].take(),
            options: message["options"].take(),
        },
        Some("withdrawn") => Incoming::Withdrawn(text(&message["request"])),
        Some("thinks") => Incoming::Thinks {
            helper: text(&message["helper"]),
            effort: text(&message["effort"]),
        },
        Some("stops") => Incoming::Stops {
            timers: message["timers"].as_u64(),
        },
        Some("finished") => Incoming::Finished {
            error: message["error"].as_str().map(str::to_owned),
            words: text(&message["words"]),
        },
        _ => return Line::Unknown,
    };
    Line::News(Said::News(number, news))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn a_package_has_the_helper_beside_the_daemon_or_in_the_resources_of_an_app() {
        let folder = TestFolder::new();
        let plain = folder.0.join("lib/paseo-daemon");
        let app = folder.0.join("App.app/Contents/MacOS/paseo-daemon");
        let resources = folder.0.join("App.app/Contents/Resources").join(HELPER);
        // It is no app, so this folder is somebody else's.
        fs::create_dir_all(folder.0.join("Resources").join(HELPER)).unwrap();
        for daemon in [&plain, &app] {
            fs::create_dir_all(daemon.parent().unwrap()).unwrap();
            assert_eq!(packaged(daemon), None);
        }

        fs::create_dir_all(&resources).unwrap();
        assert_eq!(packaged(&app), Some(resources));
        assert_eq!(packaged(&plain), None);
        for daemon in [&plain, &app] {
            let beside = daemon.with_file_name(HELPER);
            fs::create_dir(&beside).unwrap();
            assert_eq!(packaged(daemon), Some(beside));
        }
    }

    #[test]
    fn only_a_node_that_can_run_comes_before_the_one_of_the_user() {
        let folder = TestFolder::new();
        let (daemon, node) = (folder.0.join("paseo-daemon"), folder.0.join("node"));
        assert_eq!(own_node(&daemon), None);
        fs::write(&node, "").unwrap();
        fs::set_permissions(&node, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(own_node(&daemon), None);
        fs::set_permissions(&node, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(own_node(&daemon), Some(node));
    }
}
