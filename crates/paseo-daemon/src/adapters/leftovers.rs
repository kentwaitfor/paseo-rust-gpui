//! Programs of providers that would go on if the daemon crashed. Each has a record on the disk
//! while it runs, and the next daemon ends what the records still name.
//!
//! The records are Paseo's. Here a program is only ended if its record says when it started, and
//! that still fits.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::process::Command;

use super::child::ProcessGroup;
use super::files::write_private;
use crate::agents::now;
use crate::terminal_worker::processes::{Inspected, ProcessId, inspect};

/// How long a program has to end by itself.
const LIMIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Owner {
    provider: String,
    kind: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    command_line: Option<String>,
    started_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    id: String,
    owner: Owner,
    pid: ProcessId,
    command: String,
    args: Vec<String>,
    #[serde(default)]
    metadata: Map<String, Value>,
    identity: Identity,
    created_at: String,
}

/// The record of a program that runs. Dropping it removes the record, so drop it after the end.
#[derive(Debug)]
pub struct Noted(PathBuf);

impl Drop for Noted {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

fn remove(path: &Path) {
    if let Err(error) = std::fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "the record of a provider's program stays");
    }
}

fn folder(home: &Path) -> PathBuf {
    home.join("runtime").join("managed-processes")
}

/// What was started, as far as a record needs it.
pub struct Started {
    command: String,
    args: Vec<String>,
}

impl Started {
    pub fn by(command: &Command) -> Self {
        let text = |text: &OsStr| text.to_string_lossy().into_owned();
        let command = command.as_std();
        Self {
            command: text(command.get_program()),
            args: command.get_args().map(text).collect(),
        }
    }

    /// Writes down that the server of `provider` runs as `pid`. Without a record it still works,
    /// so a failure is only logged.
    pub async fn note(self, home: &Path, provider: &str, pid: ProcessId) -> Option<Noted> {
        let identity = match inspect(pid).await {
            Inspected::Alive {
                started_at,
                command,
            } => Identity {
                command_line: command,
                started_at,
            },
            Inspected::Gone | Inspected::Failed(_) => Identity::default(),
        };
        let record = Record {
            id: uuid::Uuid::new_v4().to_string(),
            owner: Owner {
                provider: provider.into(),
                kind: "helper-server".into(),
            },
            pid,
            command: self.command,
            args: self.args,
            metadata: Map::new(),
            identity,
            created_at: now(),
        };
        let folder = folder(home);
        let path = folder.join(format!("{}.json", record.id));
        let written = std::fs::create_dir_all(&folder)
            .and_then(|()| write_private(&path, serde_json::to_vec(&record)?));
        match written {
            Ok(()) => Some(Noted(path)),
            Err(error) => {
                tracing::warn!(%error, provider, "a provider's program has no record");
                None
            }
        }
    }
}

/// What a daemon left behind that is gone.
#[derive(Debug, Default)]
pub struct Leftovers(Vec<(PathBuf, Record)>);

impl Leftovers {
    /// Call this before the daemon starts programs of its own.
    pub fn find(home: &Path) -> Self {
        let entries = match std::fs::read_dir(folder(home)) {
            Ok(entries) => entries,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    tracing::warn!(%error, "the records of providers' programs cannot be read");
                }
                return Self::default();
            }
        };
        let paths = entries.filter_map(|entry| Some(entry.ok()?.path()));
        let records = paths.filter(|path| path.extension().is_some_and(|end| end == "json"));
        let read = |path: PathBuf| {
            let text = std::fs::read(&path);
            let record = text.and_then(|text| Ok(serde_json::from_slice(&text)?));
            match record {
                Ok(record) => Some((path, record)),
                Err(error) => {
                    tracing::warn!(%error, "a record of a provider's program cannot be read");
                    None
                }
            }
        };
        Self(records.filter_map(read).collect())
    }

    /// Ends the programs that are still the ones in the records.
    pub async fn end(self) {
        for (path, record) in self.0 {
            let owner = &record.owner.provider;
            match inspect(record.pid).await {
                // It may still run, so the next daemon looks again.
                Inspected::Failed(error) => {
                    tracing::warn!(error, owner, "a provider's program cannot be looked up");
                    continue;
                }
                Inspected::Alive {
                    started_at,
                    command,
                } if record.fits(started_at.as_deref(), command.as_deref()) => {
                    tracing::info!(pid = %record.pid, owner, "ending what an earlier daemon left");
                    let group = ProcessGroup::new(record.pid.get());
                    let asked = tokio::task::spawn_blocking(move || {
                        group.ask_to_end();
                        group
                    });
                    if let Ok(group) = asked.await {
                        group.wait_until_gone(LIMIT).await;
                    }
                }
                Inspected::Alive { .. } | Inspected::Gone => {}
            }
            remove(&path);
        }
    }
}

impl Record {
    /// Whether a process that has the number now is the one that was noted. Its number may belong
    /// to another program by now, so without all signs it is not.
    fn fits(&self, started_at: Option<&str>, command: Option<&str>) -> bool {
        let (Some(noted), Some(started_at), Some(command)) =
            (&self.identity.started_at, started_at, command)
        else {
            return false;
        };
        let name = Path::new(&self.command).file_name().unwrap_or_default();
        let name = name.to_string_lossy();
        if noted != started_at || name.is_empty() {
            return false;
        }
        // A script runs as its interpreter with the same words behind it.
        let own: Vec<_> = std::iter::once(&*name)
            .chain(self.args.iter().map(String::as_str))
            .collect();
        plain(command).contains(&plain(&own.join(" ")))
    }
}

/// As Paseo compares them.
fn plain(command: &str) -> String {
    let words: Vec<_> = command.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

#[cfg(test)]
mod tests {
    use rustix::process::test_kill_process;
    use tokio::process::Child;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::starting::Start;

    /// Two programs in one group, as a server that started something.
    fn start() -> (Command, Child, ProcessId) {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "sleep 60 & wait", "serve"])
            .process_group(0)
            .kill_on_drop(true);
        let child = command.start().unwrap();
        let pid = child.id().unwrap().cast_signed().try_into().unwrap();
        (command, child, pid)
    }

    fn change(noted: &Noted, change: impl FnOnce(&mut Value)) {
        let mut record: Value = serde_json::from_slice(&std::fs::read(&noted.0).unwrap()).unwrap();
        change(&mut record);
        std::fs::write(&noted.0, record.to_string()).unwrap();
    }

    fn runs(pid: ProcessId) -> bool {
        test_kill_process(pid.get()).is_ok()
    }

    #[tokio::test]
    async fn what_a_crash_left_is_ended() {
        let home = TestFolder::new();
        let (command, mut child, pid) = start();
        let noted = Started::by(&command).note(&home.0, "opencode", pid).await;
        let noted = noted.unwrap();
        let leftovers = Leftovers::find(&home.0);
        assert_eq!(leftovers.0.len(), 1);
        // The test is the parent, so it has to take the result before the group is empty.
        let ((), ended) = tokio::join!(leftovers.end(), child.wait());
        assert!(!ended.unwrap().success());
        assert!(!noted.0.exists());
    }

    #[tokio::test]
    async fn another_program_with_the_number_goes_on() {
        let home = TestFolder::new();
        let (command, _child, pid) = start();
        let changes: [fn(&mut Value); 4] = [
            |record| record["identity"]["startedAt"] = "Sat Jun 20 10:30:40 2026".into(),
            // Paseo would end this one.
            |record| record["identity"]["startedAt"] = Value::Null,
            |record| record["command"] = "/usr/bin/other".into(),
            |record| record["args"] = serde_json::json!(["serve"]),
        ];
        for wrong in changes {
            let noted = Started::by(&command).note(&home.0, "opencode", pid).await;
            let noted = noted.unwrap();
            change(&noted, wrong);
            Leftovers::find(&home.0).end().await;
            assert!(runs(pid));
            assert!(!noted.0.exists());
        }
    }

    #[tokio::test]
    async fn a_record_goes_with_its_program_and_a_broken_one_does_no_harm() {
        let home = TestFolder::new();
        assert!(Leftovers::find(&home.0).0.is_empty());
        let (command, _child, pid) = start();
        let noted = Started::by(&command).note(&home.0, "opencode", pid).await;
        std::fs::write(folder(&home.0).join("broken.json"), "{").unwrap();
        assert_eq!(Leftovers::find(&home.0).0.len(), 1);
        drop(noted);
        assert!(Leftovers::find(&home.0).0.is_empty());
        assert!(runs(pid));
    }
}
