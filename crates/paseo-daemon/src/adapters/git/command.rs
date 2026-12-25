use std::os::unix::process::ExitStatusExt;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

const LIMIT: Duration = Duration::from_secs(30);
/// How much a command may print, in bytes.
const LONGEST: u64 = 20 * 1024 * 1024;
const LONGEST_ERROR: u64 = 2048;

/// Settings that no repository can change.
const SETTINGS: [&str; 6] = [
    "-c",
    "core.quotepath=false",
    // A repository could name a program here, and Git would run it.
    "-c",
    "core.fsmonitor=false",
    // A folder that only looks like a repository could bring such settings along.
    "-c",
    "safe.bareRepository=explicit",
];

/// Why a command said nothing useful. The texts are Paseo's, because clients show them.
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("Git command failed: git {command} (exit code: {code}, signal: {signal})\n{said}")]
    Refused {
        command: String,
        code: String,
        signal: String,
        said: String,
    },
    #[error("Git command timed out after {limit}ms: git {command}", limit = LIMIT.as_millis())]
    TookTooLong { command: String },
    #[error("{0} exceeded the git output limit")]
    TooLong(&'static str),
    #[error(transparent)]
    System(#[from] std::io::Error),
}

pub struct Printed {
    pub text: String,
    /// The command printed more than this.
    pub is_cut: bool,
}

impl Printed {
    /// The text, if this is all of it. `what` names it for the user.
    pub fn whole(self, what: &'static str) -> Result<String, Failure> {
        match self.is_cut {
            true => Err(Failure::TooLong(what)),
            false => Ok(self.text),
        }
    }
}

/// Runs a command that only reads.
pub async fn run(folder: &str, args: &[&str]) -> Result<Printed, Failure> {
    let reading = tokio::time::timeout(LIMIT, read(folder, args));
    let done = reading.await;
    done.unwrap_or_else(|_| {
        Err(Failure::TookTooLong {
            command: args.join(" "),
        })
    })
}

async fn read(folder: &str, args: &[&str]) -> Result<Printed, Failure> {
    let mut child = Command::new("git")
        .args(SETTINGS)
        .args(args)
        .current_dir(folder)
        // Without this, reading can take a lock that the user's own Git command needs.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let (printed, said) = tokio::try_join!(
        up_to(LONGEST, child.stdout.take()),
        up_to(LONGEST_ERROR, child.stderr.take()),
    )?;
    let (text, is_cut) = printed;
    if is_cut {
        // The command waits until somebody reads the rest, and ends when it is dropped.
        return Ok(Printed { text, is_cut });
    }
    let status = child.wait().await?;
    if status.success() {
        return Ok(Printed { text, is_cut });
    }
    let or = |number: Option<i32>, none: &str| number.map_or(none.into(), |it| it.to_string());
    let said = said.0.trim();
    Err(Failure::Refused {
        command: args.join(" "),
        code: or(status.code(), "null"),
        signal: or(status.signal(), "none"),
        said: match said {
            "" => "(no stderr)".into(),
            said => said.into(),
        },
    })
}

async fn up_to(
    limit: u64,
    from: Option<impl AsyncRead + Unpin>,
) -> std::io::Result<(String, bool)> {
    let mut read = Vec::new();
    if let Some(from) = from {
        from.take(limit + 1).read_to_end(&mut read).await?;
    }
    let is_cut = read.len() as u64 > limit;
    Ok((String::from_utf8_lossy(&read).into_owned(), is_cut))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    #[tokio::test]
    async fn says_what_went_wrong() {
        let folder = TestFolder::new();
        let error = run(folder.0.to_str().unwrap(), &["log", "-1"]).await;
        let error = error.err().unwrap().to_string();
        let (first, second) = error.split_once('\n').unwrap();
        assert_eq!(
            first,
            "Git command failed: git log -1 (exit code: 128, signal: none)"
        );
        assert!(second.contains("not a git repository"));
    }

    #[tokio::test]
    async fn a_repository_cannot_have_a_program_run() {
        let folder = TestFolder::new();
        let path = folder.0.to_str().unwrap();
        run(path, &["init", "-q"]).await.unwrap();
        let ran = folder.0.join("ran");
        let program = format!("touch {}", ran.display());
        let set = ["config", "core.fsmonitor", &program];
        run(path, &set).await.unwrap();
        run(path, &["status"]).await.unwrap();
        assert!(!ran.exists());
    }

    #[tokio::test]
    async fn a_long_text_is_cut() {
        let read = up_to(3, Some(&b"1234"[..])).await.unwrap();
        assert_eq!(read, ("1234".into(), true));
        let read = up_to(4, Some(&b"1234"[..])).await.unwrap();
        assert_eq!(read, ("1234".into(), false));
    }
}
