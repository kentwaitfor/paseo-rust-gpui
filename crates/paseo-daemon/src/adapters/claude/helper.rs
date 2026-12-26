//! The process that runs Anthropic's Agent SDK, which only exists for Node and Python. The SDK
//! starts the user's own `claude`. One helper has one conversation.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::process::Command;
use tokio::sync::mpsc;

use crate::adapters::child::Refusal;
use crate::adapters::program::{self, Language, Launch, Line, Program};
use crate::adapters::starting::output_of;
use crate::providers::ProviderError;

const HELPER: &str = "claude-helper";
/// Claude Code reads the project and starts its MCP servers before it answers.
const OPEN_LIMIT: Duration = Duration::from_secs(90);
const ANSWER_LIMIT: Duration = Duration::from_secs(30);
/// There can be many files.
const REWIND_LIMIT: Duration = Duration::from_secs(300);
/// After this the helper is ended instead, which stops Claude for sure.
const INTERRUPT_LIMIT: Duration = Duration::from_secs(5);
const END_LIMIT: Duration = Duration::from_secs(3);

/// What the daemon must not pass on: they are about the program that started the daemon, which may
/// be Claude Code itself. The SDK sets its own.
const INHERITED: [&str; 2] = ["CLAUDE_CODE_ENTRYPOINT", "CLAUDE_AGENT_SDK_VERSION"];

/// What the helper says by itself.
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
    /// Claude Code ended, and the helper is about to.
    Finished {
        error: Option<String>,
        /// The last lines that Claude Code wrote for people.
        words: String,
    },
    /// The helper ended. Always the last message.
    Ended(String),
}

/// Dropping it ends the helper, `claude` and everything that it started.
pub struct Helper(Program);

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

impl Helper {
    /// Opens a conversation. `launch` is for `claude`. With the options for the SDK, and settings for Claude Code or `null`.
    pub async fn open(
        cwd: &str,
        launch: &Launch,
        options: &Value,
        flags: &Value,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Incoming>), Unopened> {
        let folder = folder().ok_or_else(|| ProviderError("Claude's helper is missing".into()))?;
        let mut command = node();
        for name in INHERITED {
            command.env_remove(name);
        }
        command
            .arg(folder.join("helper.mjs"))
            .current_dir(cwd)
            // Without this Claude Code does not say when a turn that nobody asked for is over.
            .env("CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS", "1");
        let language = Language {
            name: "Claude's helper",
            read,
            ended: |end| Incoming::Ended(end.to_string()),
            lost: |_| Refusal::Ended,
        };
        let started = Program::start(command, language)?;
        let (program, mut incoming) = started
            .ok_or_else(|| ProviderError("Claude needs Node.js, which is not installed".into()))?;
        let helper = Self(program);
        let mut environment = launch.environment.clone();
        environment.retain(|name, _| !INHERITED.contains(&name.as_str()));
        let opened = helper
            .ask(
                OPEN_LIMIT,
                "open",
                json!({
                    "options": options,
                    "flags": flags,
                    "arguments": launch.arguments,
                    "environment": environment,
                }),
            )
            .await;
        if let Err(refused) = opened {
            while let Ok(news) = incoming.try_recv() {
                if let Incoming::Finished { error, words } = news {
                    let error = error.unwrap_or_default();
                    return Err(Unopened::Ended { error, words });
                }
            }
            return Err(refused.into());
        }
        Ok((helper, incoming))
    }

    async fn ask(&self, limit: Duration, name: &str, with: Value) -> Result<Value, ProviderError> {
        let request = |id| {
            let mut request = json!({ "id": id, "command": name });
            if let (Some(request), Value::Object(with)) = (request.as_object_mut(), with) {
                request.extend(with);
            }
            request
        };
        let answer = self.0.ask(limit, request).await;
        answer.map_err(|refusal| {
            ProviderError(match refusal {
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

    /// Ends the helper's input, which makes Claude Code save and end.
    pub async fn close(&self) {
        self.0.close(END_LIMIT).await;
    }
}

fn read(mut message: Value) -> Line<Incoming> {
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
    Line::News(match message["event"].as_str() {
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
    })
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
