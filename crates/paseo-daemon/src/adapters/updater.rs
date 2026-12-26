//! Runs a program's own updater, whose output the user can read.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Stdio;

use paseo_core::program_updates::{Outcome, Piece, Voice};
use rustix::process::{Pid, Signal, kill_process};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use super::program::{How, Launch};
use crate::adapters::starting::Start;
use crate::providers::{ProviderError, Report, Stop};

/// The most that is read at once, as in Node.
const PIECE: usize = 64 * 1024;

/// For a program that the daemon starts once for each agent.
pub fn updated_for_new_agents(name: &str) -> String {
    format!(
        "{name} is updated. New agents use the new version; running agents keep theirs until \
         restarted."
    )
}

/// The installed program without the links that lead to it. `None` if it is not installed.
pub async fn real_path(launch: &Launch) -> Option<PathBuf> {
    let found = launch.find()?;
    Some(tokio::fs::canonicalize(&found).await.unwrap_or(found))
}

/// `shown` is how to name the program, and `done` what people read when it worked.
pub async fn run(
    launch: &Launch,
    shown: &str,
    argument: &str,
    done: String,
    report: Report<'_>,
    stop: Stop,
) -> Result<Outcome, ProviderError> {
    let mut words = vec![shown];
    words.extend(launch.arguments.iter().map(String::as_str));
    words.push(argument);
    let line = words.join(" ");
    report(Piece {
        voice: Voice::Message,
        text: format!("Running {line}\n"),
    });
    let mut command = launch.command();
    command
        .arg(argument)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    follow(command, shown, &line, done, report, stop).await
}

async fn follow(
    mut command: Command,
    shown: &str,
    line: &str,
    done: String,
    report: Report<'_>,
    stop: Stop,
) -> Result<Outcome, ProviderError> {
    let mut child = command.start().map_err(|error| {
        ProviderError(match error.kind() {
            ErrorKind::NotFound => format!("spawn {shown} ENOENT"),
            ErrorKind::PermissionDenied => format!("spawn {shown} EACCES"),
            _ => error.to_string(),
        })
    })?;
    let id = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let ended = async {
        tokio::join!(
            read(stdout, Voice::Stdout, report),
            read(stderr, Voice::Stderr, report),
        );
        child.wait().await
    };
    let status = tokio::select! {
        status = ended => status.map_err(|error| ProviderError(error.to_string()))?,
        () = stop => {
            // Nobody has waited for the program yet, so the number still belongs to it. It may finish what it does.
            if let Some(id) = id
                && let Err(error) = kill_process(id, Signal::TERM)
            {
                tracing::warn!(%error, "an updater cannot be stopped");
            }
            return Err(ProviderError("The operation was aborted".into()));
        }
    };
    let how = How::from(status);
    Ok(match &how {
        How::Code(0) => Outcome::Succeeded(done),
        How::Code(code) => Outcome::Failed(format!("{line} exited with code {code}")),
        _ => {
            let signal = how.signal_name().unwrap_or_else(|| how.to_string());
            Outcome::Failed(format!("{line} stopped by {signal}"))
        }
    })
}

async fn read(from: Option<impl AsyncRead + Unpin>, voice: Voice, report: Report<'_>) {
    let Some(mut from) = from else { return };
    let mut bytes = vec![0; PIECE];
    let mut letters = Letters::default();
    let tell = |text: String| {
        if !text.is_empty() {
            report(Piece { voice, text });
        }
    };
    loop {
        match from.read(&mut bytes).await {
            Ok(0) => break,
            Ok(count) => tell(letters.read(&bytes[..count])),
            Err(error) => {
                tracing::warn!(%error, "the output of an updater cannot be read");
                break;
            }
        }
    }
    tell(letters.rest());
}

/// Text that comes in pieces, which can end inside a letter.
#[derive(Default)]
struct Letters(Vec<u8>);

impl Letters {
    fn read(&mut self, bytes: &[u8]) -> String {
        self.0.extend_from_slice(bytes);
        let last = self.0.utf8_chunks().last();
        let broken = last.map_or(&[][..], |last| last.invalid());
        // The last letter can go on in the next piece.
        let goes_on = std::str::from_utf8(broken).is_err_and(|error| error.error_len().is_none());
        let kept = if goes_on { broken.len() } else { 0 };
        let rest = self.0.split_off(self.0.len() - kept);
        let read = std::mem::replace(&mut self.0, rest);
        String::from_utf8_lossy(&read).into_owned()
    }

    fn rest(self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::sync::Mutex;
    use std::time::Duration;

    use super::*;

    /// The updater is this script.
    fn launch(script: &str) -> Launch {
        Launch {
            program: "/bin/sh".into(),
            arguments: vec!["-c".into(), script.into()],
            ..Launch::default()
        }
    }

    async fn run(script: &str, stop: Stop) -> (Result<Outcome, ProviderError>, Vec<Piece>) {
        let told = Mutex::new(vec![]);
        let report = |piece| told.lock().unwrap().push(piece);
        let launch = launch(script);
        let ended = super::run(&launch, "sh", "update", "Done.".into(), &report, stop).await;
        (ended, told.into_inner().unwrap())
    }

    fn said(told: &[Piece], voice: Voice) -> String {
        let said = told.iter().filter(|piece| piece.voice == voice);
        said.map(|piece| &*piece.text).collect()
    }

    #[tokio::test]
    async fn passes_the_output_on() {
        let script = "echo \"to $0\"; echo no >&2";
        let (ended, told) = run(script, Box::pin(pending())).await;
        assert_eq!(ended.unwrap(), Outcome::Succeeded("Done.".into()));
        assert_eq!(said(&told, Voice::Stdout), "to update\n");
        assert_eq!(said(&told, Voice::Stderr), "no\n");
        let first = format!("Running sh -c {script} update\n");
        assert_eq!(told[0].voice, Voice::Message);
        assert_eq!(told[0].text, first);
    }

    #[tokio::test]
    async fn says_how_it_failed() {
        let failed = |text: &str| Outcome::Failed(text.into());
        let (ended, _) = run("exit 3", Box::pin(pending())).await;
        let code = failed("sh -c exit 3 update exited with code 3");
        assert_eq!(ended.unwrap(), code);
        let (ended, _) = run("kill -TERM $$", Box::pin(pending())).await;
        let signal = failed("sh -c kill -TERM $$ update stopped by SIGTERM");
        assert_eq!(ended.unwrap(), signal);
    }

    #[tokio::test]
    async fn asks_it_to_end_when_the_daemon_stops() {
        let folder = crate::adapters::files::TestFolder::new();
        let note = folder.0.join("note");
        let (ready, note) = (folder.0.join("ready"), note.display().to_string());
        let script = format!(
            "trap 'echo ended > {note}; exit' TERM; echo > {}; while :; do sleep 0.05; done",
            ready.display()
        );
        let stop = async move {
            while !ready.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let (ended, _) = run(&script, Box::pin(stop)).await;
        assert_eq!(ended.unwrap_err().to_string(), "The operation was aborted");
        while !std::fs::read_to_string(&note).is_ok_and(|text| text == "ended\n") {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[test]
    fn letters_can_come_in_pieces() {
        let mut letters = Letters::default();
        let crab = "🦀".as_bytes();
        assert_eq!(letters.read(&[b"a", &crab[..3]].concat()), "a");
        assert_eq!(letters.read(&crab[3..]), "🦀");
        assert_eq!(letters.read(b"b\xffc\xf0"), "b\u{fffd}c");
        assert_eq!(letters.read(b"d"), "\u{fffd}d");
        assert_eq!(letters.read(&crab[..2]), "");
        assert_eq!(letters.rest(), "\u{fffd}");
    }
}
