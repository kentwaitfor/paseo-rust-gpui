//! What the system says about processes. A number alone does not tell whether it is still the same
//! process, but the number with the time of its start does.
//!
//! The times are what `ps` writes, because Paseo compares them as text too.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::process::Stdio;
use std::time::Duration;

use rustix::io::Errno;
use rustix::process::{Signal, kill_process};
use tokio::process::Command;

use crate::adapters::starting::output_of;

pub use super::record::ProcessId;

const LIMIT: Duration = Duration::from_secs(15);
/// `ps` writes a time like this: `Sat Jun 20 10:30:40 2026`.
const TIME: usize = 24;

/// Only Linux tells to which session a process belongs.
pub const TELLS_SESSIONS: bool = cfg!(target_os = "linux");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inspected {
    Gone,
    Alive {
        started_at: Option<String>,
        command: Option<String>,
    },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub id: ProcessId,
    pub parent: i32,
    pub session: Option<i32>,
    pub started_at: String,
}

/// `None` if it ran and found nothing.
async fn ps(arguments: &[&str]) -> io::Result<Option<String>> {
    let mut ps = Command::new("ps");
    ps.args(arguments)
        // Every reader has to get the same text.
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(LIMIT, output_of(&mut ps)).await??;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    match output.status.code() {
        Some(0) => Ok(Some(text)),
        Some(_) => Ok(None),
        None => Err(io::Error::other("ps was stopped")),
    }
}

pub async fn inspect(process: ProcessId) -> Inspected {
    let id = process.to_string();
    let line = match ps(&["-ww", "-p", &id, "-o", "lstart=", "-o", "command="]).await {
        Ok(line) => line.unwrap_or_default(),
        Err(error) => return Inspected::Failed(error.to_string()),
    };
    let line = line.trim_end();
    if line.is_empty() {
        return Inspected::Gone;
    }
    let (started_at, command) = line.split_at_checked(TIME).unwrap_or((line, ""));
    let text = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    Inspected::Alive {
        started_at: text(started_at),
        command: text(command),
    }
}

pub async fn all() -> io::Result<Vec<Process>> {
    let columns = if TELLS_SESSIONS {
        &["pid=", "ppid=", "sid=", "lstart="][..]
    } else {
        &["pid=", "ppid=", "lstart="]
    };
    let columns = columns.iter().flat_map(|column| ["-o", column]);
    let arguments: Vec<_> = ["-A", "-ww"].into_iter().chain(columns).collect();
    let text = ps(&arguments).await?.unwrap_or_default();
    let all: Vec<_> = text.lines().filter_map(process).collect();
    if all.is_empty() {
        return Err(io::Error::other("ps returned no processes"));
    }
    Ok(all)
}

fn process(line: &str) -> Option<Process> {
    let mut rest = line;
    let mut number = || {
        let (number, after) = rest.trim_start().split_once(char::is_whitespace)?;
        rest = after;
        number.parse::<i32>().ok()
    };
    let (id, parent) = (number()?, number()?);
    let session = if TELLS_SESSIONS {
        Some(number()?)
    } else {
        None
    };
    let time = rest.trim();
    Some(Process {
        id: id.try_into().ok()?,
        parent,
        session,
        started_at: time.get(..TIME).unwrap_or(time).trim().to_owned(),
    })
}

/// What `root` started, and what they started. On Linux this includes everything in the session of
/// a terminal's program, which the system keeps together after the program ended.
pub fn below(all: &[Process], root: ProcessId) -> Vec<&Process> {
    let mut children: HashMap<i32, Vec<&Process>> = HashMap::new();
    for one in all {
        children.entry(one.parent).or_default().push(one);
    }
    let mut seen = HashSet::from([root]);
    let mut found: Vec<&Process> = all
        .iter()
        .filter(|one| one.session == Some(root.into()) && seen.insert(one.id))
        .collect();
    let mut parents: VecDeque<ProcessId> = [root]
        .into_iter()
        .chain(found.iter().map(|one| one.id))
        .collect();
    while let Some(parent) = parents.pop_front() {
        for child in children.get(&parent.into()).into_iter().flatten() {
            if seen.insert(child.id) {
                found.push(child);
                parents.push_back(child.id);
            }
        }
    }
    found
}

/// Kills a process and what it started, and what they started. Other processes of its session stay.
pub async fn kill_tree(root: ProcessId) -> io::Result<()> {
    let mut all = all().await?;
    for one in &mut all {
        one.session = None;
    }
    let started = below(&all, root).into_iter().map(|one| one.id);
    for process in [root].into_iter().chain(started) {
        match kill_process(process.get(), Signal::KILL) {
            Err(error) if error != Errno::SRCH => return Err(error.into()),
            _ => {}
        }
    }
    Ok(())
}

/// What the process got when it started, on Linux. `None` if it is gone.
pub fn environment(process: ProcessId) -> io::Result<Option<Vec<String>>> {
    match std::fs::read(format!("/proc/{process}/environ")) {
        Ok(text) => {
            let entries = text.split(|byte| *byte == 0);
            let entries = entries.filter(|entry| !entry.is_empty());
            let entries = entries.map(|entry| String::from_utf8_lossy(entry).into_owned());
            Ok(Some(entries.collect()))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        // The process ended while it was read.
        Err(error) if error.raw_os_error() == Some(rustix::io::Errno::SRCH.raw_os_error()) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(number: i32) -> ProcessId {
        number.try_into().unwrap()
    }

    #[tokio::test]
    async fn a_process_has_the_same_time_in_both_lists() {
        let own = ProcessId::own();
        let Inspected::Alive {
            started_at: Some(started_at),
            command: Some(_),
        } = inspect(own).await
        else {
            panic!("this process runs");
        };
        let all = all().await.unwrap();
        let one = all.iter().find(|one| one.id == own).unwrap();
        assert_eq!(one.started_at, started_at);
        assert_eq!(started_at.len(), TIME);
        // Higher than the system gives out.
        assert_eq!(inspect(id(i32::MAX)).await, Inspected::Gone);
    }

    #[test]
    fn what_a_terminal_started_is_found_by_its_parents_and_its_session() {
        let process = |own, parent, session| Process {
            id: id(own),
            parent,
            session: Some(session),
            started_at: String::new(),
        };
        let all = [
            process(10, 1, 10),
            process(11, 10, 10),
            // Left alone by its parent, and it has a child in a session of its own.
            process(12, 1, 10),
            process(13, 12, 13),
            process(20, 1, 20),
        ];
        let below = |root| -> Vec<i32> {
            let found = below(&all, id(root));
            let mut found: Vec<_> = found.iter().map(|one| one.id.into()).collect();
            found.sort_unstable();
            found
        };
        assert_eq!(below(10), [11, 12, 13]);
        assert_eq!(below(20), [0; 0]);
    }
}
