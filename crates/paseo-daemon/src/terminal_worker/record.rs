//! What a worker writes down about itself, for the daemons after the one that started it.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use paseo_terminals::Id;
use rustix::process::Pid;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::adapters::files;
use crate::adapters::lock_file::{boot_id, started_since_boot};

/// Comes before the record's name in the arguments of a worker, so that no other process is taken
/// for it.
pub const MARKER: &str = "--paseo-terminal-worker";

/// The number of a process, which is never one of the numbers that stand for several.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "i32", into = "i32")]
pub struct ProcessId(Pid);

impl ProcessId {
    pub fn own() -> Self {
        Self(rustix::process::getpid())
    }

    pub fn get(self) -> Pid {
        self.0
    }
}

impl TryFrom<i32> for ProcessId {
    type Error = &'static str;

    fn try_from(number: i32) -> Result<Self, Self::Error> {
        let pid = (number > 0).then(|| Pid::from_raw(number)).flatten();
        pid.map(Self).ok_or("not the number of a process")
    }
}

impl From<ProcessId> for i32 {
    fn from(id: ProcessId) -> Self {
        id.0.as_raw_nonzero().get()
    }
}

impl fmt::Display for ProcessId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        i32::from(*self).fmt(f)
    }
}

/// The name of a record, which is also part of file names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RecordId(String);

impl RecordId {
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RecordId {
    type Error = &'static str;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        let fits = |letter: char| letter.is_ascii_alphanumeric() || letter == '-';
        if name.is_empty() || !name.chars().all(fits) {
            return Err("not the name of a record");
        }
        Ok(Self(name))
    }
}

impl From<RecordId> for String {
    fn from(id: RecordId) -> Self {
        id.0
    }
}

/// The program of one terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalProgram {
    pub id: Id,
    pub pid: ProcessId,
    /// When it started, as [`super::processes`] tells it. Without this it is never ended by force.
    pub started_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    #[serde(rename = "worker")]
    Worker,
    #[serde(rename = "terminal program")]
    TerminalProgram,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Worker => "worker",
            Self::TerminalProgram => "terminal program",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    #[serde(rename = "still alive")]
    StillAlive,
    #[serde(rename = "inspection failed")]
    InspectionFailed,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StillAlive => "still alive",
            Self::InspectionFailed => "inspection failed",
        }
    }
}

/// A process that could not be ended for sure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unresolved {
    pub pid: ProcessId,
    pub role: Role,
    pub reason: Reason,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Closing {
    pub unresolved: Vec<Unresolved>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub record_id: RecordId,
    pub pid: ProcessId,
    pub boot_id: Option<String>,
    pub created_at: String,
    /// Not always a number that this daemon can read, when a later one wrote it.
    pub protocol_version: Value,
    pub paseo_version: String,
    pub socket_path: PathBuf,
    pub secret: String,
    /// The copy of the daemon's program that the worker runs from.
    pub runtime: Option<String>,
    pub terminals: Vec<TerminalProgram>,
    /// Only when somebody wanted all of it to end, and not everything did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing: Option<Closing>,
}

impl Record {
    /// The numbers in a record from before a restart of the machine belong to other processes.
    pub fn is_of_this_boot(&self) -> bool {
        match (&self.boot_id, boot_id()) {
            (Some(id), Some(now)) => *id == now,
            _ => started_since_boot(&self.created_at),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The one that somebody wrote who wanted all of it to end, if there is one. A worker writes
    /// its own again and again, so that wish cannot be there.
    pub path: PathBuf,
    pub record: Record,
    /// The worker's own, if it is still there.
    pub own: Option<PathBuf>,
}

/// A record that nobody can read says nothing about what still runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub path: PathBuf,
    pub error: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Records {
    pub found: Vec<Found>,
    pub unreadable: Vec<Unreadable>,
}

pub fn folder(home: &Path) -> PathBuf {
    home.join("terminal-worker")
}

pub fn path_of(home: &Path, worker: ProcessId) -> PathBuf {
    folder(home).join(format!("{worker}.json"))
}

pub fn closing_path(home: &Path, record: &RecordId) -> PathBuf {
    folder(home).join(format!("closing-{}.json", record.as_str()))
}

pub fn write(path: &Path, record: &Record) -> io::Result<()> {
    let text = serde_json::to_string_pretty(record)?;
    files::write_private(path, text + "\n")
}

pub fn read(path: &Path) -> io::Result<Record> {
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

/// Every record in the data folder.
pub fn all(home: &Path) -> io::Result<Records> {
    let mut names = match fs::read_dir(folder(home)) {
        Ok(entries) => entries
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<io::Result<Vec<_>>>()?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Records::default()),
        Err(error) => return Err(error),
    };
    names.sort();
    let mut records = Records::default();
    let (mut own, mut closing) = (vec![], vec![]);
    for name in names {
        let Some(kind) = name.strip_suffix(".json") else {
            continue;
        };
        let list = if !kind.is_empty() && kind.bytes().all(|digit| digit.is_ascii_digit()) {
            &mut own
        } else if kind.starts_with("closing-") {
            &mut closing
        } else {
            continue;
        };
        let path = folder(home).join(&name);
        match read(&path) {
            Ok(record) => list.push((path, record)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => records.unreadable.push(Unreadable {
                path,
                error: error.to_string(),
            }),
        }
    }
    for (path, mut record) in closing {
        let same =
            |(_, one): &(_, Record)| one.record_id == record.record_id && one.pid == record.pid;
        let of_worker = own.iter().position(same).map(|index| own.remove(index));
        let own = of_worker.map(|(path, now)| {
            // The worker can have started more since.
            let known: HashSet<_> = record.terminals.iter().map(|one| one.pid).collect();
            let new = now.terminals.into_iter();
            record
                .terminals
                .extend(new.filter(|one| !known.contains(&one.pid)));
            path
        });
        records.found.push(Found { path, record, own });
    }
    let own = own.into_iter().map(|(path, record)| Found {
        own: Some(path.clone()),
        path,
        record,
    });
    records.found.extend(own);
    Ok(records)
}

/// Removes a record with its socket. A later worker can have the same process number, and what is
/// its own stays.
pub fn retire(found: &Found) -> io::Result<()> {
    if found.own.as_ref() != Some(&found.path) {
        remove(&found.path)?;
    }
    if let Some(own) = &found.own {
        match read(own) {
            Ok(now) if now.record_id == found.record.record_id => remove(own)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Ok(_) | Err(_) => return Ok(()),
        }
    }
    remove(&found.record.socket_path)
}

pub fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    pub fn record(home: &Path, id: &str, pid: ProcessId) -> Record {
        let id = RecordId::try_from(id.to_owned()).unwrap();
        Record {
            socket_path: home.join(format!("tw-{}.sock", id.as_str())),
            record_id: id,
            pid,
            boot_id: boot_id(),
            created_at: format!("{:.3}", jiff::Timestamp::now()),
            protocol_version: 1.into(),
            paseo_version: "0".into(),
            secret: "s".into(),
            runtime: None,
            terminals: vec![],
            closing: None,
        }
    }

    pub fn program(id: &str, pid: ProcessId, started_at: Option<&str>) -> TerminalProgram {
        TerminalProgram {
            id: Id::new(id),
            pid,
            started_at: started_at.map(str::to_owned),
        }
    }

    #[test]
    fn a_wish_to_end_everything_counts_more_than_the_workers_record() {
        let home = TestFolder::new();
        let home = &home.0;
        files::private_folder(&folder(home)).unwrap();
        let pid = |number| ProcessId::try_from(number).unwrap();
        let mut old = record(home, "a", pid(7));
        old.terminals = vec![program("t", pid(8), None)];
        let unresolved = vec![Unresolved {
            pid: pid(7),
            role: Role::Worker,
            reason: Reason::StillAlive,
            detail: "d".into(),
        }];
        old.closing = Some(Closing { unresolved });
        let closing = closing_path(home, &old.record_id);
        write(&closing, &old).unwrap();
        let mut now = record(home, "a", pid(7));
        now.terminals = vec![program("t", pid(8), None), program("u", pid(9), None)];
        let own = path_of(home, pid(7));
        write(&own, &now).unwrap();
        write(&path_of(home, pid(70)), &record(home, "b", pid(70))).unwrap();
        fs::write(path_of(home, pid(71)), "{ not json").unwrap();
        fs::write(folder(home).join("x.json"), "").unwrap();

        let records = all(home).unwrap();
        assert_eq!(records.unreadable.len(), 1);
        let [first, second] = &records.found[..] else {
            panic!("{records:?}");
        };
        assert_eq!((&first.path, &first.own), (&closing, &Some(own.clone())));
        assert_eq!(first.record.terminals, now.terminals);
        assert!(first.record.closing.is_some());
        assert_eq!(second.record.record_id.as_str(), "b");

        // Another worker got the same number.
        write(&own, &record(home, "c", pid(7))).unwrap();
        retire(first).unwrap();
        assert!(!closing.exists() && own.exists());
    }

    #[test]
    fn numbers_that_stand_for_several_processes_are_refused() {
        for number in [0, -1, -8] {
            assert!(ProcessId::try_from(number).is_err());
        }
        assert!(RecordId::try_from("../a".to_owned()).is_err());
    }
}
