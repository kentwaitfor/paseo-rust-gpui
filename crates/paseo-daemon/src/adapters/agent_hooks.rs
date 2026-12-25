//! Hooks in the user's own agent programs, which tell the daemon what an agent in a terminal does.
//!
//! This changes settings that belong to the user. It happens only while the user wants it, and only
//! what Paseo put there is changed or removed.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use paseo_core::project_config::whole_numbers;
use serde_json::{Map, Value, json};
use tokio::sync::Mutex;

use super::files::{private_folder, read_optional, write_private};

/// OpenCode loads this file by itself.
const PLUGIN: &str = include_str!("agent_hooks/paseo-terminal-activity.js");

const CLAUDE: Program = Program {
    name: "claude",
    events: &[
        "UserPromptSubmit",
        "Stop",
        "StopFailure",
        "SessionEnd",
        "Notification",
        "PostToolUse",
    ],
    commands: &["command"],
};

const CODEX: Program = Program {
    name: "codex",
    events: &[
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "PermissionRequest",
        "Stop",
    ],
    commands: &["command", "commandWindows", "command_windows"],
};

/// A program with a file of hooks.
struct Program {
    name: &'static str,
    events: &'static [&'static str],
    /// Every field of a hook that can have its command. The first is for a shell.
    commands: &'static [&'static str],
}

#[derive(Debug, thiserror::Error)]
enum HookError {
    #[error("{}: {error}", path.display())]
    Disk { path: PathBuf, error: io::Error },
    #[error("{}: {error}", path.display())]
    NotJson {
        path: PathBuf,
        error: serde_json::Error,
    },
}

/// The files that the hooks are in.
#[derive(Debug, Clone)]
struct Files {
    claude: PathBuf,
    codex: PathBuf,
    opencode: PathBuf,
}

/// Has the hooks in place while the user wants them.
pub struct AgentHooks {
    files: Files,
    /// Whether the user wanted them last time. Held during a change.
    wanted: Mutex<bool>,
}

impl AgentHooks {
    pub fn new(user_home: &Path, variable: impl Fn(&str) -> Option<String>) -> Self {
        let set = |name: &str| {
            let set = variable(name).filter(|value| !value.is_empty());
            set.map(PathBuf::from)
        };
        let folder = |name: &str, usual: PathBuf| set(name).unwrap_or(usual);
        let settings = folder("XDG_CONFIG_HOME", user_home.join(".config"));
        Self {
            files: Files {
                claude: folder("CLAUDE_CONFIG_DIR", user_home.join(".claude"))
                    .join("settings.json"),
                codex: folder("CODEX_HOME", user_home.join(".codex")).join("hooks.json"),
                opencode: folder("OPENCODE_CONFIG_DIR", settings.join("opencode"))
                    .join("plugins/paseo-terminal-activity.js"),
            },
            wanted: Mutex::new(false),
        }
    }

    /// Installs or removes the hooks if `wanted` says something new. Until the user first wants
    /// them, nothing is touched. A failure is only logged.
    pub async fn follow(&self, wanted: impl FnOnce() -> bool) {
        let mut before = self.wanted.lock().await;
        let wanted = wanted();
        if std::mem::replace(&mut *before, wanted) == wanted {
            return;
        }
        let files = self.files.clone();
        let work = move || {
            if wanted {
                files.install();
            } else if let Err(error) = files.remove() {
                tracing::warn!(%error, "Failed to remove terminal activity hooks");
            }
        };
        if let Err(error) = tokio::task::spawn_blocking(work).await {
            tracing::error!(%error, "the work on terminal activity hooks broke off");
        }
    }
}

impl Files {
    fn install(&self) {
        for (provider, installed) in [
            (
                CLAUDE.name,
                change(&self.claude, |file| CLAUDE.install(file)),
            ),
            (CODEX.name, change(&self.codex, |file| CODEX.install(file))),
            ("opencode", put_plugin(&self.opencode)),
        ] {
            if let Err(error) = installed {
                tracing::warn!(
                    %error,
                    provider,
                    "Failed to install terminal activity hook provider"
                );
            }
        }
    }

    /// Like Paseo, this stops at the first failure.
    fn remove(&self) -> Result<(), HookError> {
        change(&self.claude, |file| CLAUDE.remove(file))?;
        change(&self.codex, |file| CODEX.remove(file))?;
        match fs::remove_file(&self.opencode) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(disk(&self.opencode)(error))
            }
            _ => Ok(()),
        }
    }
}

fn disk(path: &Path) -> impl FnOnce(io::Error) -> HookError {
    let path = path.to_owned();
    move |error| HookError::Disk { path, error }
}

fn put_plugin(path: &Path) -> Result<(), HookError> {
    let before = read_optional(path).map_err(disk(path))?;
    if before.is_some_and(|before| ended(before) == PLUGIN) {
        return Ok(());
    }
    write(path, PLUGIN)
}

/// Reads the settings, and writes them if they are different then. Without a file they are empty.
fn change(path: &Path, change: impl FnOnce(&mut Map<String, Value>)) -> Result<(), HookError> {
    let before = read_optional(path).map_err(disk(path))?;
    let parsed = before.as_deref().map(serde_json::from_str);
    let parsed = parsed.transpose().map_err(|error| HookError::NotJson {
        path: path.to_owned(),
        error,
    })?;
    let mut settings = match parsed {
        Some(Value::Object(settings)) => settings,
        _ => Map::new(),
    };
    change(&mut settings);
    let mut settings = Value::Object(settings);
    whole_numbers(&mut settings);
    let after = format!("{settings:#}\n");
    if before.is_some_and(|before| ended(before) == after) {
        return Ok(());
    }
    write(path, &after)
}

/// The text with a line end.
fn ended(mut text: String) -> String {
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

fn write(path: &Path, text: &str) -> Result<(), HookError> {
    let folder = path.parent().unwrap_or(path);
    let written = private_folder(folder).and_then(|()| write_private(path, text));
    written.map_err(disk(path))
}

impl Program {
    fn install(&self, settings: &mut Map<String, Value>) {
        let mut hooks = hooks(settings);
        for event in self.events {
            let mut entries = self.without_own(hooks.get(*event));
            entries.push(self.own(event));
            hooks.insert((*event).into(), entries.into());
        }
        settings.insert("hooks".into(), hooks.into());
    }

    fn remove(&self, settings: &mut Map<String, Value>) {
        let mut hooks = hooks(settings);
        for event in self.events {
            let entries = self.without_own(hooks.get(*event));
            if entries.is_empty() {
                hooks.shift_remove(*event);
            } else {
                hooks.insert((*event).into(), entries.into());
            }
        }
        settings.insert("hooks".into(), hooks.into());
    }

    /// It does nothing outside of Paseo's terminals.
    fn own(&self, event: &str) -> Value {
        let tell = format!("hooks {} {event}", self.name);
        let mut hook = json!({
            "type": "command",
            "command": format!(
                "if [ -n \"$PASEO_TERMINAL_ID\" ]; then \"${{PASEO_HOOK_CLI:-paseo}}\" {tell}; fi"
            ),
        });
        if self.commands.contains(&"commandWindows") {
            hook["commandWindows"] = format!(
                "if defined PASEO_TERMINAL_ID (if defined PASEO_HOOK_CLI (\"%PASEO_HOOK_CLI%\" {tell}) else (paseo {tell})) else (exit /b 0)"
            )
            .into();
        }
        hook["timeout"] = 10.into();
        json!({ "matcher": "", "hooks": [hook] })
    }

    /// What the user has for an event. Entries without a hook go too, as in Paseo.
    fn without_own(&self, entries: Option<&Value>) -> Vec<Value> {
        let marker = format!("hooks {}", self.name);
        let is_own = |hook: &Value| {
            let mut commands = self.commands.iter().filter_map(|name| hook[*name].as_str());
            commands.any(|command| command.contains(&marker))
        };
        let entries = entries.and_then(Value::as_array).into_iter().flatten();
        let entries = entries.filter(|entry| entry.is_object());
        let kept = entries.filter_map(|entry| {
            let hooks = entry["hooks"].as_array()?.iter();
            let hooks: Vec<_> = hooks
                .filter(|hook| hook.is_object() && !is_own(hook))
                .cloned()
                .collect();
            let mut entry = entry.clone();
            (!hooks.is_empty()).then(|| {
                entry["hooks"] = hooks.into();
                entry
            })
        });
        kept.collect()
    }
}

fn hooks(settings: &Map<String, Value>) -> Map<String, Value> {
    let hooks = settings.get("hooks").and_then(Value::as_object);
    hooks.cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    fn hooks_in(folder: &TestFolder, set: &[(&str, &str)]) -> AgentHooks {
        AgentHooks::new(&folder.0, |name| {
            let found = set.iter().find(|(other, _)| *other == name);
            found.map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn finds_the_folders_of_the_programs() {
        let folder = TestFolder::new();
        let home = &folder.0;
        let Files {
            claude,
            codex,
            opencode,
        } = hooks_in(&folder, &[("CODEX_HOME", "")]).files;
        assert_eq!(claude, home.join(".claude/settings.json"));
        assert_eq!(codex, home.join(".codex/hooks.json"));
        let plugin = "plugins/paseo-terminal-activity.js";
        assert_eq!(opencode, home.join(".config/opencode").join(plugin));
        let set = [("XDG_CONFIG_HOME", "/x"), ("CODEX_HOME", "/c")];
        let files = hooks_in(&folder, &set).files;
        assert_eq!(files.opencode, Path::new("/x/opencode").join(plugin));
        assert_eq!(files.codex, Path::new("/c/hooks.json"));
        let own = [("XDG_CONFIG_HOME", "/x"), ("OPENCODE_CONFIG_DIR", "/o")];
        let files = hooks_in(&folder, &own).files;
        assert_eq!(files.opencode, Path::new("/o").join(plugin));
    }

    #[tokio::test]
    async fn touches_nothing_until_the_user_wants_it() {
        let folder = TestFolder::new();
        let hooks = hooks_in(&folder, &[]);
        let count = || fs::read_dir(&folder.0).unwrap().count();
        let before = count();
        hooks.follow(|| false).await;
        assert_eq!(count(), before);
        hooks.follow(|| true).await;
        assert!(hooks.files.opencode.exists());
        // What the user changes meanwhile stays, until the setting changes again.
        fs::write(&hooks.files.codex, "{}").unwrap();
        hooks.follow(|| true).await;
        assert_eq!(fs::read_to_string(&hooks.files.codex).unwrap(), "{}");
        hooks.follow(|| false).await;
        assert!(!hooks.files.opencode.exists());
    }
}
