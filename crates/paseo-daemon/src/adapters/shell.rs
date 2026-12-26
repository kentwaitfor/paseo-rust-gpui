//! Runs the commands that a project has for its worktrees, and tells what they write while they run.

use std::collections::BTreeMap;
use std::io;
use std::process::Stdio;
use std::time::Duration;

use paseo_core::workspaces::setup::Stream;
use rustix::process::Pid;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, ChildStderr, ChildStdout};
use tokio::time::Instant;

use super::child::ProcessGroup;
use super::program;
use crate::adapters::starting::Start;

/// How long a command has to end by itself after it was asked to.
const PATIENCE: Duration = Duration::from_secs(1);
/// The most that is read at once, in bytes.
const PIECE: usize = 64 * 1024;

/// What a running command does.
#[derive(Debug, PartialEq, Eq)]
pub enum Heard {
    Wrote(Stream, String),
    /// `None` if it did not end by itself.
    Ended(Option<i32>),
}

pub struct Running {
    child: Child,
    group: Option<ProcessGroup>,
    output: Pipe<ChildStdout>,
    errors: Pipe<ChildStderr>,
    since: Instant,
}

struct Pipe<R> {
    /// `None` once everything is read.
    from: Option<R>,
    piece: Vec<u8>,
}

impl<R: AsyncRead + Unpin> Pipe<R> {
    fn new(from: Option<R>) -> Self {
        Self {
            from,
            piece: vec![0; PIECE],
        }
    }

    /// Waits for more. `None` at the end.
    async fn read(&mut self) -> Option<String> {
        let read = self.from.as_mut()?.read(&mut self.piece).await;
        let length = read.unwrap_or(0);
        if length == 0 {
            self.from = None;
            return None;
        }
        Some(String::from_utf8_lossy(&self.piece[..length]).into_owned())
    }
}

/// Starts a command line in `folder`. An error says what Paseo says then.
pub fn start(
    line: &str,
    folder: &str,
    variables: &BTreeMap<String, String>,
) -> Result<Running, String> {
    let mut child = program::command("bash")
        .args(["-c", line])
        .current_dir(folder)
        .envs(variables)
        // Bash would run this file first.
        .env_remove("BASH_ENV")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .start()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => "spawn bash ENOENT".to_owned(),
            io::ErrorKind::PermissionDenied => "spawn bash EACCES".to_owned(),
            _ => error.to_string(),
        })?;
    let leader = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
    Ok(Running {
        group: leader.map(ProcessGroup::new),
        output: Pipe::new(child.stdout.take()),
        errors: Pipe::new(child.stderr.take()),
        child,
        since: Instant::now(),
    })
}

impl Running {
    /// Waits for what comes next. Nothing is lost if somebody stops waiting. As in Paseo, a command
    /// also goes on as long as something that it started can still write.
    pub async fn next(&mut self) -> Heard {
        while self.output.from.is_some() || self.errors.from.is_some() {
            let (stream, text) = tokio::select! {
                // What it wrote to both at the same time looks better in this order, as in Paseo.
                biased;
                text = self.output.read(), if self.output.from.is_some() => (Stream::Output, text),
                text = self.errors.read(), if self.errors.from.is_some() => (Stream::Errors, text),
            };
            if let Some(text) = text {
                return Heard::Wrote(stream, text);
            }
        }
        let status = self.child.wait().await;
        Heard::Ended(status.ok().and_then(|status| status.code()))
    }

    pub fn took(&self) -> Duration {
        self.since.elapsed()
    }

    /// Ends the command and everything it started.
    pub async fn stop(&mut self) {
        if let Some(group) = &self.group {
            group.ask_to_end();
            // The system only forgets the command once somebody waited for it.
            let _ = tokio::join!(
                group.wait_until_gone(PATIENCE),
                tokio::time::timeout(PATIENCE * 2, self.child.wait()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    async fn all(line: &str, folder: &TestFolder) -> (String, String, Option<i32>) {
        let variables = [("NAME".to_owned(), "value".to_owned())].into();
        let folder = folder.0.to_string_lossy();
        let mut running = start(line, &folder, &variables).unwrap();
        let (mut output, mut errors) = (String::new(), String::new());
        loop {
            match running.next().await {
                Heard::Wrote(Stream::Output, text) => output += &text,
                Heard::Wrote(Stream::Errors, text) => errors += &text,
                Heard::Ended(code) => return (output, errors, code),
            }
        }
    }

    #[tokio::test]
    async fn a_command_tells_what_it_writes_and_how_it_ended() {
        let folder = TestFolder::new();
        let line = "echo $NAME; [[ -t 0 ]] || echo no >&2; exit 3";
        let ended = all(line, &folder).await;
        assert_eq!(ended, ("value\n".into(), "no\n".into(), Some(3)));
        assert_eq!(all("kill -9 $$", &folder).await.2, None);
    }

    #[tokio::test]
    async fn a_command_without_its_folder_does_not_start() {
        let refused = start("true", "/no/such/folder", &BTreeMap::new());
        assert_eq!(refused.err().as_deref(), Some("spawn bash ENOENT"));
    }

    #[tokio::test]
    async fn everything_ends_with_a_command_that_is_stopped() {
        let folder = TestFolder::new();
        // The second one does not listen.
        let line = "sleep 60 & (trap '' TERM; echo ready; while :; do sleep 0.05; done)";
        let path = folder.0.to_string_lossy();
        let mut running = start(line, &path, &BTreeMap::new()).unwrap();
        let ready = Heard::Wrote(Stream::Output, "ready\n".into());
        assert_eq!(running.next().await, ready);
        running.stop().await;
        // Nobody can write any more, so nothing else is left.
        assert_eq!(running.next().await, Heard::Ended(None));
    }
}
