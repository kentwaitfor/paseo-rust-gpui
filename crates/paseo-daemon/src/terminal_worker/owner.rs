//! Whether a process is still the worker or the program that a record names. This is asked before
//! anything is sent to it, because the system gives the numbers of ended processes to new ones.

use std::time::Duration;

use jiff::Timestamp;
use jiff::fmt::strtime;
use jiff::tz::TimeZone;
use rustix::io::Errno;
use rustix::process::test_kill_process;

use super::link::{Link, Probed, probe};
use super::processes::{Inspected, inspect};
use super::record::{MARKER, Record, TerminalProgram};

/// `ps` tells the time without its zone, and the clock can have changed.
const MARGIN: Duration = Duration::from_hours(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Worker {
    Gone,
    /// The number belongs to another process.
    Unrelated,
    /// It listens.
    Owned,
    /// It is a worker, but nobody can reach it any more.
    Stranded,
    /// Nobody listens, and it is unclear what the process is. It is left alone and given up, so that
    /// a broken `ps` does not stand in the way of new workers.
    Unverified(String),
    /// It is unclear whether it listens. It is left alone, but not given up.
    Unknown(String),
}

impl Worker {
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Owned | Self::Stranded | Self::Unknown(_))
    }
}

pub async fn worker(record: &Record) -> Worker {
    match test_kill_process(record.pid.get()) {
        Err(Errno::SRCH) => return Worker::Gone,
        // A worker runs as the user whose data folder this is.
        Err(Errno::PERM) => return Worker::Unrelated,
        _ => {}
    }
    match probe(&record.socket_path).await {
        Probed::Accepting => Worker::Owned,
        Probed::Unknown => Worker::Unknown("worker socket probe inconclusive".into()),
        Probed::Refused => silent(record, inspect(record.pid).await),
    }
}

/// Asked right before force is used against a worker.
pub async fn worker_to_kill(record: &Record) -> Worker {
    let found = worker(record).await;
    let own_socket = format!("-{}.sock", record.record_id.as_str());
    let path = record.socket_path.to_string_lossy();
    if found != Worker::Owned || path.ends_with(&own_socket) {
        return found;
    }
    // The name of the socket does not say whose it is, but only the right worker knows the secret.
    match Link::open(record, Duration::from_secs(1)).await {
        Ok(_) => found,
        Err(_) => Worker::Unknown("socket ownership could not be authenticated".into()),
    }
}

/// A worker that does not listen.
fn silent(record: &Record, inspected: Inspected) -> Worker {
    let (started_at, command) = match inspected {
        Inspected::Gone => return Worker::Gone,
        Inspected::Failed(error) => {
            return Worker::Unverified(format!("inspection failed: {error}"));
        }
        Inspected::Alive {
            started_at,
            command,
        } => (started_at, command),
    };
    if started_at.is_some_and(|at| is_later(&at, &record.created_at)) {
        return Worker::Unrelated;
    }
    let Some(command) = command else {
        return Worker::Unverified("command line unavailable".into());
    };
    let words: Vec<_> = command.split_whitespace().collect();
    let own = [MARKER, record.record_id.as_str()];
    if words.windows(2).any(|two| two == own) {
        Worker::Stranded
    } else {
        Worker::Unrelated
    }
}

/// Whether a process started after the record was written.
fn is_later(started_at: &str, created_at: &str) -> bool {
    let started = strtime::parse("%a %b %e %H:%M:%S %Y", started_at)
        .and_then(|time| time.to_datetime())
        .and_then(|time| time.to_zoned_datetime(TimeZone::system()));
    let (Ok(started), Ok(created)) = (started, created_at.parse::<Timestamp>()) else {
        return false;
    };
    started
        .timestamp()
        .duration_since(created)
        .try_into()
        .is_ok_and(|after: Duration| after > MARGIN)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    Gone,
    Unrelated,
    Owned,
    Unknown(String),
}

impl Program {
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Owned | Self::Unknown(_))
    }
}

/// Its command says nothing, because a program can become another one.
pub async fn program(recorded: &TerminalProgram) -> Program {
    by_birth(recorded.started_at.as_deref(), inspect(recorded.pid).await)
}

fn by_birth(recorded: Option<&str>, inspected: Inspected) -> Program {
    match inspected {
        Inspected::Gone => Program::Gone,
        Inspected::Failed(error) => Program::Unknown(format!("inspection failed: {error}")),
        Inspected::Alive { started_at, .. } => match (recorded, started_at) {
            (Some(recorded), Some(started_at)) if recorded == started_at => Program::Owned,
            (Some(_), Some(_)) => Program::Unrelated,
            _ => Program::Unknown("birth time unavailable".into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::record::ProcessId;
    use super::super::record::tests::record;
    use super::*;

    #[test]
    fn a_worker_that_does_not_listen_is_known_by_its_command() {
        let mut record = record(Path::new("/h"), "abc", ProcessId::own());
        record.created_at = "2026-06-20T10:30:40.000Z".into();
        let alive = |started_at: &str, command: &str| Inspected::Alive {
            started_at: Some(started_at.into()).filter(|text: &String| !text.is_empty()),
            command: Some(command.into()).filter(|text: &String| !text.is_empty()),
        };
        let own = "/p/paseo --paseo-terminal-worker abc --home /h";
        let time = "Sat Jun 20 10:30:40 2026";
        // In every time zone.
        let days_later = "Tue Jun 23 10:30:40 2026";
        let unverified = |why: &str| Worker::Unverified(why.into());
        let cases = [
            (Inspected::Gone, Worker::Gone),
            (
                Inspected::Failed("e".into()),
                unverified("inspection failed: e"),
            ),
            (alive("", own), Worker::Stranded),
            (alive("Fri Jun 19 10:30:40 2026", own), Worker::Stranded),
            (alive(days_later, own), Worker::Unrelated),
            (alive("", ""), unverified("command line unavailable")),
            (alive("", "vim abc"), Worker::Unrelated),
            (
                alive("", "/p/paseo --paseo-terminal-worker abd"),
                Worker::Unrelated,
            ),
        ];
        for (inspected, expected) in cases {
            let shown = format!("{inspected:?}");
            assert_eq!(silent(&record, inspected), expected, "{shown}");
        }

        let birth = |recorded, inspected| by_birth(recorded, inspected);
        assert_eq!(birth(Some(time), alive(time, "a")), Program::Owned);
        assert_eq!(
            birth(Some(time), alive(days_later, "a")),
            Program::Unrelated
        );
        assert_eq!(birth(Some(time), Inspected::Gone), Program::Gone);
        for (recorded, started_at) in [(None, time), (Some(time), "")] {
            let found = birth(recorded, alive(started_at, "a"));
            assert_eq!(found, Program::Unknown("birth time unavailable".into()));
        }
    }
}
