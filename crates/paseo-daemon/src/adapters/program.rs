//! A provider's program that is talked to over stdin and stdout, one JSON message a line.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustix::process::Pid;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;

use super::child::{ProcessGroup, Refusal, Replies, lock};
use crate::providers::{Opening, ProviderError};

/// About the daemon and the program that started it. An agent must not take them for its own.
const FOREIGN: [&str; 8] = [
    "PASEO_NODE_ENV",
    "PASEO_DESKTOP_MANAGED",
    "PASEO_SUPERVISED",
    "ELECTRON_RUN_AS_NODE",
    "ELECTRON_NO_ATTACH_CONSOLE",
    "ESBUILD_BINARY_PATH",
    "CLAUDECODE",
    "CLAUDE_CODE_SSE_PORT",
];

/// How to start a provider's program: as usual, or as the user's settings say.
#[derive(Debug, Clone, Default)]
pub struct Launch {
    pub program: String,
    /// Whether the user chose the program.
    pub is_chosen: bool,
    /// Before the arguments that the daemon adds.
    pub arguments: Vec<String>,
    pub environment: BTreeMap<String, String>,
}

impl Launch {
    /// The same for one agent. What the program starts can find out where it belongs.
    pub fn for_agent(&self, opening: &Opening) -> Self {
        let mut launch = self.clone();
        let mut tell = |name: &str, value: &str| {
            launch.environment.insert(name.into(), value.into());
        };
        tell("PASEO_AGENT_ID", &opening.agent);
        tell("PASEO_AGENT_CWD", &opening.cwd);
        if let Some(workspace) = &opening.workspace {
            tell("PASEO_WORKSPACE_ID", workspace);
        }
        launch
    }

    /// `chosen` is the user's own program with its arguments.
    pub fn new(
        usual: &str,
        chosen: Option<Vec<String>>,
        mut environment: BTreeMap<String, String>,
    ) -> Self {
        environment.retain(|name, _| !FOREIGN.contains(&name.as_str()));
        let mut chosen = chosen.into_iter().flatten().peekable();
        Self {
            is_chosen: chosen.peek().is_some(),
            program: chosen.next().unwrap_or_else(|| usual.into()),
            arguments: chosen.collect(),
            environment,
        }
    }

    /// The program's whole path. `None` if it is not installed.
    pub fn find(&self) -> Option<PathBuf> {
        if self.program.contains('/') {
            return Some(PathBuf::from(&self.program)).filter(can_run);
        }
        self.find_all().next()
    }

    /// All programs with this name that a shell could find.
    pub fn find_all(&self) -> impl Iterator<Item = PathBuf> {
        let folders = std::env::var_os("PATH").unwrap_or_default();
        let folders: Vec<_> = std::env::split_paths(&folders).collect();
        let programs = folders.into_iter().map(|folder| folder.join(&self.program));
        programs.filter(can_run)
    }

    /// The program as it is started.
    pub fn path(&self) -> String {
        let found = self.find();
        found.map_or_else(|| self.program.clone(), |path| path.display().to_string())
    }

    /// The same without what the user's settings add to the environment.
    pub fn without_environment(&self) -> Self {
        Self {
            environment: BTreeMap::new(),
            ..self.clone()
        }
    }

    pub fn command(&self) -> Command {
        // A `PATH` of the user's settings is for the program, not for finding it.
        let mut command = match self.find() {
            Some(program) => command(program),
            None => command(&self.program),
        };
        command.args(&self.arguments).envs(&self.environment);
        command
    }

    /// A variable as the program sees it.
    pub fn variable(&self, name: &str) -> Option<OsString> {
        let own = self.environment.get(name).map(OsString::from);
        own.or_else(|| std::env::var_os(name))
    }
}

fn can_run(program: &PathBuf) -> bool {
    program.is_file() && rustix::fs::access(program, rustix::fs::Access::EXEC_OK).is_ok()
}

/// A program without the daemon's own variables.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    for name in FOREIGN {
        command.env_remove(name);
    }
    command
}

/// `None` if the program is not installed. `name` is what people call it.
pub fn installed<T>(name: &str, started: std::io::Result<T>) -> Result<Option<T>, ProviderError> {
    match started {
        Ok(started) => Ok(Some(started)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(ProviderError(format!("{name} cannot start: {error}"))),
    }
}

/// What one line of the program means.
pub enum Line<T> {
    /// The answer to the request with this number.
    Reply(u64, Result<Value, Refusal>),
    News(T),
    Unknown,
}

/// How a program's messages are read.
pub struct Language<T> {
    /// What people call the program.
    pub name: &'static str,
    pub read: fn(Value) -> Line<T>,
    /// The last message, with the reason why the program ended.
    pub ended: fn(String) -> T,
}

/// A running program. Dropping it ends the program and everything it started.
pub struct Program {
    outgoing: Mutex<Option<mpsc::UnboundedSender<String>>>,
    replies: Arc<Replies>,
    group: Arc<ProcessGroup>,
}

impl Program {
    /// `None` if the program is not installed.
    pub fn start<T: Send + 'static>(
        mut command: Command,
        language: Language<T>,
    ) -> Result<Option<(Self, mpsc::UnboundedReceiver<T>)>, ProviderError> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command.kill_on_drop(true).process_group(0);
        let name = language.name;
        let Some(mut child) = installed(name, command.spawn())? else {
            return Ok(None);
        };
        let id = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
        let parts = (
            id,
            child.stdin.take(),
            child.stdout.take(),
            child.stderr.take(),
        );
        let (Some(id), Some(stdin), Some(stdout), Some(stderr)) = parts else {
            return Err(ProviderError(format!("{name} ended at once")));
        };
        let (outgoing, lines) = mpsc::unbounded_channel();
        let (sender, incoming) = mpsc::unbounded_channel();
        let program = Self {
            outgoing: Mutex::new(Some(outgoing)),
            replies: Arc::default(),
            group: Arc::new(ProcessGroup::new(id)),
        };
        tokio::spawn(write_lines(stdin, lines));
        let errors = tokio::spawn(last_words(name, stderr));
        let (replies, group) = (Arc::clone(&program.replies), Arc::clone(&program.group));
        tokio::spawn(async move {
            read_lines(stdout, &language, &replies, &sender).await;
            // Its commands are found through it, so they are looked up while it can still be there.
            group.note_descendants();
            let why = reason(name, child, errors.await.unwrap_or_default()).await;
            replies.close();
            group.wait_until_gone(Duration::ZERO).await;
            // Nobody listens any more if the agent closed.
            drop(sender.send((language.ended)(why)));
        });
        Ok(Some((program, incoming)))
    }

    pub fn send(&self, message: &Value) -> Result<(), Refusal> {
        let outgoing = lock(&self.outgoing);
        let sent = outgoing
            .as_ref()
            .map(|lines| lines.send(format!("{message}\n")));
        match sent {
            Some(Ok(())) => Ok(()),
            Some(Err(_)) | None => Err(Refusal::Ended),
        }
    }

    /// Sends what `message` makes of the request's number, and waits for the answer.
    pub async fn ask(
        &self,
        limit: Duration,
        message: impl FnOnce(u64) -> Value,
    ) -> Result<Value, Refusal> {
        let (id, reply) = self.replies.expect()?;
        self.send(&message(id))?;
        reply.wait(limit).await
    }

    /// Ends the program's input, which makes it save and end. After `limit` it is ended by force.
    pub async fn close(&self, limit: Duration) {
        let group = Arc::clone(&self.group);
        // `ps` takes a moment.
        let noted = tokio::task::spawn_blocking(move || group.note_descendants()).await;
        if let Err(error) = noted {
            tracing::error!(%error, "a provider's commands were not looked up");
        }
        lock(&self.outgoing).take();
        self.group.wait_until_gone(limit).await;
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        self.group.kill();
    }
}

/// Ends the program's input when the last sender is gone. If the program is gone instead, reading
/// from it reports that.
async fn write_lines(mut stdin: ChildStdin, mut lines: mpsc::UnboundedReceiver<String>) {
    while let Some(line) = lines.recv().await {
        if stdin.write_all(line.as_bytes()).await.is_err() {
            return;
        }
    }
}

async fn read_lines<T>(
    stdout: ChildStdout,
    language: &Language<T>,
    replies: &Replies,
    incoming: &mpsc::UnboundedSender<T>,
) {
    let name = language.name;
    let mut lines = BufReader::new(stdout).lines();
    loop {
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(%error, name, "a provider cannot be read");
                return;
            }
        };
        let message = match read_line(&line) {
            Ok(message) => message,
            Err(error) => {
                tracing::warn!(%error, name, "a provider sent an unreadable line");
                continue;
            }
        };
        match (language.read)(message) {
            Line::Reply(id, answer) => replies.deliver(id, answer),
            // Nobody listens to a program that is only asked for its models.
            Line::News(news) => drop(incoming.send(news)),
            Line::Unknown => tracing::debug!(name, "a provider sent an unknown message"),
        }
    }
}

/// JavaScript can cut a pair of surrogates in half and write the half down. Paseo passes it on, but
/// Rust has no such text, so the half becomes U+FFFD.
fn read_line(line: &str) -> serde_json::Result<Value> {
    serde_json::from_str(line).or_else(|error| match without_halves(line) {
        Some(whole) => serde_json::from_str(&whole),
        None => Err(error),
    })
}

/// `None` if every pair is complete.
fn without_halves(line: &str) -> Option<String> {
    const HIGH: RangeInclusive<u32> = 0xd800..=0xdbff;
    const LOW: RangeInclusive<u32> = 0xdc00..=0xdfff;
    // The number of an escape such as `\ud83d` at this place.
    let escape = |at: usize| {
        let digits = line.get(at..at + 6)?.strip_prefix("\\u")?;
        let hex = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        u32::from_str_radix(digits, 16).ok().filter(|_| hex)
    };
    let mut whole = String::with_capacity(line.len());
    let (mut copied, mut at) = (0, 0);
    while let Some(found) = line[at..].find('\\') {
        at += found;
        at += match (escape(at), escape(at + 6)) {
            (Some(high), Some(low)) if HIGH.contains(&high) && LOW.contains(&low) => 12,
            (Some(half), _) if HIGH.contains(&half) || LOW.contains(&half) => {
                whole.push_str(&line[copied..at]);
                whole.push_str("\\ufffd");
                copied = at + 6;
                6
            }
            (Some(_), _) => 6,
            // An escaped backslash does not begin another escape.
            (None, _) => {
                let next = line[at + 1..].chars().next();
                1 + next.map_or(0, char::len_utf8)
            }
        };
    }
    if copied == 0 {
        return None;
    }
    whole.push_str(&line[copied..]);
    Some(whole)
}

/// Keeps the end of what the program writes for people, for when it fails.
async fn last_words(name: &'static str, stderr: ChildStderr) -> String {
    const KEPT: usize = 20;
    let mut kept = VecDeque::new();
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        tracing::debug!(line, name, "a provider wrote");
        if kept.len() == KEPT {
            kept.pop_front();
        }
        kept.push_back(line);
    }
    Vec::from(kept).join("\n")
}

async fn reason(name: &str, mut child: Child, words: String) -> String {
    let how = match child.wait().await {
        Ok(status) => status.to_string(),
        Err(error) => error.to_string(),
    };
    format!("{name} ended ({how})\n{words}")
        .trim_end()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_a_pair_of_surrogates_does_not_lose_the_line() {
        let read = |text: &str| {
            let line = format!(r#"{{"a":"{text}"}}"#);
            read_line(&line).unwrap()["a"].as_str().unwrap().to_owned()
        };
        assert_eq!(read(r"a\ud83d b"), "a\u{fffd} b");
        assert_eq!(read(r"\ude42\ud83d\ude42\ud83d"), "\u{fffd}🙂\u{fffd}");
        assert_eq!(read(r"\ud83d\ud83d\ude42"), "\u{fffd}🙂");
        // The first is only text about an escape.
        assert_eq!(read(r"\\ud83d \\\ud83d"), "\\ud83d \\\u{fffd}");
        assert_eq!(read(r"é\nü\ud83d"), "é\nü\u{fffd}");
    }

    #[test]
    fn a_line_that_is_no_json_is_still_refused() {
        for line in ["", "\\", r"\ud83d", r#"{"a":"\ud83d}"#, "\\é", r#""\ud83"#] {
            assert!(read_line(line).is_err(), "{line}");
        }
    }
}
