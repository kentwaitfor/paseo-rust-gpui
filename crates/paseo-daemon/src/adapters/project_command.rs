//! Runs a command that a project's `paseo.json` asks for, such as one that cleans up a worktree.

use std::process::Stdio;
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::io::{AsyncRead, AsyncReadExt};

use super::child::ProcessGroup;
use super::program;
use crate::adapters::starting::Start;

/// How many characters of its output are kept, from the end.
const KEPT: usize = 64 * 1024;
/// How long a command that has to stop may take for that.
const PATIENCE: Duration = Duration::from_secs(1);

/// How a command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// `None` if a signal ended it, or if it did not start.
    Ended {
        code: Option<i32>,
        /// What it said about errors.
        errors: String,
    },
    TookTooLong,
}

/// Runs a command line in `folder` with these additional variables. After `limit`, it and everything it started
/// are ended.
pub async fn run(line: &str, folder: &str, variables: &[(&str, String)], limit: Duration) -> End {
    let mut command = program::command("bash");
    command
        .args(["-c", line])
        .current_dir(folder)
        .envs(variables.iter().map(|(name, value)| (name, value)))
        // Bash would run this file first.
        .env_remove("BASH_ENV")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    let mut child = match command.start() {
        Ok(child) => child,
        Err(error) => {
            let errors = match error.kind() {
                std::io::ErrorKind::NotFound => "spawn bash ENOENT".into(),
                _ => error.to_string(),
            };
            return End::Ended { code: None, errors };
        }
    };
    let leader = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
    let group = leader.map(ProcessGroup::new);
    let (output, errors) = (child.stdout.take(), child.stderr.take());
    // It is over when nothing writes any more, and not when the shell ends.
    let over = async { tokio::join!(end_of(output), end_of(errors), child.wait()) };
    let Ok((_, errors, status)) = tokio::time::timeout(limit, over).await else {
        if let Some(group) = group {
            group.note_descendants();
            let _ = kill_process_group(group.leader(), Signal::TERM);
            let ended = tokio::time::timeout(PATIENCE, child.wait()).await;
            // The group counts as there until somebody took the shell's result.
            group
                .wait_until_gone(if ended.is_ok() {
                    PATIENCE
                } else {
                    Duration::ZERO
                })
                .await;
        }
        return End::TookTooLong;
    };
    End::Ended {
        code: status.ok().and_then(|status| status.code()),
        errors,
    }
}

/// The last part of what a command says, without colors.
async fn end_of(from: Option<impl AsyncRead + Unpin>) -> String {
    let mut kept = Vec::new();
    let mut dropped = 0;
    if let Some(mut from) = from {
        let mut part = [0; 8192];
        while let Ok(count @ 1..) = from.read(&mut part).await {
            kept.extend_from_slice(&part[..count]);
            // Not each time, because that would move everything for every few bytes. Four is the longest letter.
            if kept.len() > KEPT * 8 {
                let more = kept.len() - KEPT * 4;
                dropped += String::from_utf8_lossy(&kept[..more]).chars().count();
                kept.drain(..more);
            }
        }
    }
    let text = without_colors(&String::from_utf8_lossy(&kept));
    let more = text.chars().count().saturating_sub(KEPT);
    if more + dropped == 0 {
        return text;
    }
    let text: String = text.chars().skip(more).collect();
    format!(
        "...<{} earlier characters omitted>...\n{text}",
        more + dropped
    )
}

/// Takes out what only a terminal understands.
fn without_colors(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter != '\u{1b}' {
            plain.push(letter);
            continue;
        }
        match letters.next() {
            Some('[') => while letters.next().is_some_and(|it| !('@'..='~').contains(&it)) {},
            Some(']') => {
                while let Some(it) = letters.next() {
                    if it == '\u{7}' || (it == '\u{1b}' && letters.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    async fn run_there(folder: &TestFolder, line: &str, limit: Duration) -> End {
        let variables = [("GREETING", "hello you".to_owned())];
        run(line, folder.0.to_str().unwrap(), &variables, limit).await
    }

    #[tokio::test]
    async fn a_command_runs_in_its_folder_with_its_variables() {
        let folder = TestFolder::new();
        let line =
            "echo \"$GREETING\" > said; [ -t 0 ] || printf '\\033[31mbad\\033[0m\\n' >&2; exit 3";
        let end = run_there(&folder, line, Duration::from_secs(20)).await;
        let expected = End::Ended {
            code: Some(3),
            errors: "bad\n".into(),
        };
        assert_eq!(end, expected);
        let said = std::fs::read_to_string(folder.0.join("said")).unwrap();
        assert_eq!(said, "hello you\n");
        let gone = run("true", "/nowhere/at/all", &[], Duration::from_secs(20)).await;
        assert!(matches!(gone, End::Ended { code: None, .. }));
    }

    #[tokio::test]
    async fn everything_ends_when_the_time_is_over() {
        let folder = TestFolder::new();
        let line = "(trap '' TERM; sleep 3; touch late) & trap '' TERM; sleep 60 & wait; sleep 60";
        let end = run_there(&folder, line, Duration::from_millis(300)).await;
        assert_eq!(end, End::TookTooLong);
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(!folder.0.join("late").exists());
    }

    #[tokio::test]
    async fn only_the_end_of_a_long_text_is_kept() {
        let text = format!("{}ä", "x".repeat(KEPT * 9));
        let kept = end_of(Some(text.as_bytes())).await;
        let (first, rest) = kept.split_once('\n').unwrap();
        let omitted = KEPT * 8 + 1;
        assert_eq!(
            first,
            format!("...<{omitted} earlier characters omitted>...")
        );
        assert_eq!((rest.chars().count(), rest.ends_with("xä")), (KEPT, true));
    }
}
