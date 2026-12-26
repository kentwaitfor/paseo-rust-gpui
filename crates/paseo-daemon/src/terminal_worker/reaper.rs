//! Ends terminals for good, also when their worker does not answer or is gone.
//!
//! Every process is checked before it is ended, because its number can belong to another one by
//! now. What cannot be ended for sure stays in a record, so that somebody can try again.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use paseo_terminals::Id;
use rustix::io::Errno;
use rustix::process::{Signal, kill_process, kill_process_group};
use tokio::time::{Instant, sleep};

use super::owner::{self, Program, Worker};
use super::processes::{self, TELLS_SESSIONS};
use super::record::{
    self, Closing, Found, ProcessId, Reason, Record, Role, TerminalProgram, Unreadable, Unresolved,
};
use super::{link, runtime};

/// How long a worker has to end its terminals.
pub const GRACE: Duration = Duration::from_secs(5);
/// How long everything has to be gone after force was used.
const FORCED: Duration = Duration::from_secs(3);
const PAUSE: Duration = Duration::from_millis(100);

#[derive(Debug, thiserror::Error)]
pub enum ReapError {
    #[error(transparent)]
    NotConfirmed(#[from] NotConfirmed),
    #[error("terminal worker records cannot be used: {0}")]
    Io(#[from] io::Error),
}

/// What may still run. The text is Paseo's.
#[derive(Debug, Default)]
pub struct NotConfirmed {
    pub unresolved: Vec<Unresolved>,
    pub unreadable: Vec<Unreadable>,
}

impl std::error::Error for NotConfirmed {}

impl fmt::Display for NotConfirmed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Terminal cleanup was not confirmed.")?;
        if !self.unresolved.is_empty() {
            write!(f, "\nThese processes may still be running:")?;
            for one in &self.unresolved {
                let (role, reason) = (one.role.as_str(), one.reason.as_str());
                write!(f, "\n  pid {} ({role}): {reason} ({})", one.pid, one.detail)?;
            }
            let hint = "Their record is kept; the next `paseo daemon stop` retries the cleanup.";
            write!(f, "\n{hint}")?;
        }
        if !self.unreadable.is_empty() {
            let what =
                "These records cannot be read, so the processes they name cannot be checked:";
            write!(f, "\n{what}")?;
            for one in &self.unreadable {
                write!(f, "\n  {}: {}", one.path.display(), one.error)?;
            }
            let hint = "Repair or remove each once you have checked its processes are gone.";
            write!(f, "\n{hint}")?;
        }
        Ok(())
    }
}

/// What an earlier try could not end.
pub fn unconfirmed(home: &Path) -> Result<Vec<Unresolved>, ReapError> {
    let records = record::all(home)?;
    let closing = records
        .found
        .into_iter()
        .filter_map(|one| one.record.closing);
    let unresolved = closing.flat_map(|closing| closing.unresolved).collect();
    if records.unreadable.is_empty() {
        return Ok(unresolved);
    }
    Err(NotConfirmed {
        unresolved,
        unreadable: records.unreadable,
    }
    .into())
}

/// Ends everything that the records name, or only those in `only`. Without any `grace` the workers
/// are not asked first.
pub async fn reap(home: &Path, grace: Duration, only: Option<&[PathBuf]>) -> Result<(), ReapError> {
    let is_wanted = |path: &PathBuf| only.is_none_or(|only| only.contains(path));
    let records = record::all(home)?;
    let mut left = NotConfirmed::default();
    for one in records.unreadable {
        if is_wanted(&one.path) {
            tracing::warn!(path = %one.path.display(), error = one.error, "unreadable terminal worker record");
            left.unreadable.push(one);
        }
    }
    for one in records.found {
        if is_wanted(&one.path) || one.own.as_ref().is_some_and(is_wanted) {
            left.unresolved.extend(reap_one(home, one, grace).await?);
        }
    }
    runtime::prune(home)?;
    if left.unresolved.is_empty() && left.unreadable.is_empty() {
        Ok(())
    } else {
        Err(left.into())
    }
}

/// Tries again what an earlier try could not end. For somebody who does not want to touch the terminals of a daemon that
/// runs.
pub async fn retry(home: &Path) -> Result<(), ReapError> {
    let records = record::all(home)?;
    let found = records.found.into_iter();
    let closing = found.filter(|one| one.record.closing.is_some());
    let unreadable = records.unreadable.into_iter().map(|one| one.path);
    let paths: Vec<_> = closing.map(|one| one.path).chain(unreadable).collect();
    if paths.is_empty() {
        return Ok(());
    }
    reap(home, Duration::ZERO, Some(&paths)).await
}

struct Candidate {
    program: TerminalProgram,
    state: Program,
    /// Why it is unclear what it started. Then the end is never confirmed, even without the
    /// program itself.
    unclear: Option<String>,
}

struct Tracked<'a> {
    record: &'a Record,
    worker: Worker,
    candidates: Vec<Candidate>,
}

async fn reap_one(home: &Path, found: Found, grace: Duration) -> io::Result<Vec<Unresolved>> {
    let record = &found.record;
    if !record.is_of_this_boot() {
        record::retire(&found)?;
        return Ok(vec![]);
    }
    let worker = owner::worker(record).await;
    let (candidates, no_list) = candidates(record).await;
    let mut tracked = Tracked {
        record,
        worker,
        candidates,
    };
    // Without the list nothing is ended: the programs that a program started could not be found any
    // more once it is gone.
    if no_list.is_none() {
        if tracked.worker == Worker::Owned && !grace.is_zero() {
            let until = Instant::now() + grace;
            let asked = link::shut_down(record, grace).await;
            tracked.settle(until).await;
            // One without terminals ends when its daemon leaves, so it can be gone before it hears this.
            if let Err(error) = asked
                && tracked.worker.is_open()
            {
                tracing::warn!(%error, worker = %record.pid, "a terminal worker does not answer");
            }
        }
        if tracked.is_open() {
            tracked.kill().await;
            tracked.settle(Instant::now() + FORCED).await;
        }
    }
    let (unresolved, terminals) = tracked.unresolved(no_list.as_deref());
    if unresolved.is_empty() {
        if let Worker::Unverified(reason) = &tracked.worker {
            tracing::warn!(reason, process = %record.pid, "gave up a terminal worker without ending it");
        }
        record::retire(&found)?;
        return Ok(unresolved);
    }
    let closing = Closing {
        unresolved: unresolved.clone(),
    };
    let record = Record {
        terminals,
        closing: Some(closing),
        ..record.clone()
    };
    record::write(&record::closing_path(home, &record.record_id), &record)?;
    Ok(unresolved)
}

impl Tracked<'_> {
    fn is_open(&self) -> bool {
        self.worker.is_open() || self.candidates.iter().any(|one| one.state.is_open())
    }

    async fn look(&mut self) {
        if self.worker.is_open() {
            self.worker = owner::worker(self.record).await;
        }
        for one in &mut self.candidates {
            if one.state.is_open() {
                one.state = owner::program(&one.program).await;
            }
        }
    }

    /// Waits until all of it is gone.
    async fn settle(&mut self, until: Instant) {
        self.look().await;
        while self.is_open() && Instant::now() < until {
            sleep(PAUSE).await;
            self.look().await;
        }
    }

    async fn kill(&mut self) {
        if matches!(self.worker, Worker::Owned | Worker::Stranded) {
            self.worker = owner::worker_to_kill(self.record).await;
            if matches!(self.worker, Worker::Owned | Worker::Stranded) {
                force(kill_process(self.record.pid.get(), Signal::KILL));
                tracing::info!(worker = %self.record.pid, "ended a terminal worker by force");
            }
        }
        for one in &mut self.candidates {
            if one.state != Program::Owned {
                continue;
            }
            one.state = owner::program(&one.program).await;
            if one.state == Program::Owned {
                let process = one.program.pid;
                // The first program of a terminal leads a group, and the others lead none or one of
                // their own.
                force(kill_process_group(process.get(), Signal::KILL));
                force(kill_process(process.get(), Signal::KILL));
                tracing::info!(%process, terminal = %one.program.id, "ended a program by force");
            }
        }
    }

    /// With what stays in the record.
    fn unresolved(&self, no_list: Option<&str>) -> (Vec<Unresolved>, Vec<TerminalProgram>) {
        let describe = |pid, role, unknown: Option<&String>| {
            let (reason, detail) = match (unknown, no_list) {
                (Some(why), _) => (Reason::InspectionFailed, why.clone()),
                (None, Some(why)) => (Reason::InspectionFailed, format!("not signaled: {why}")),
                (None, None) => (Reason::StillAlive, "survived SIGKILL".into()),
            };
            Unresolved {
                pid,
                role,
                reason,
                detail,
            }
        };
        let mut unresolved = vec![];
        if self.worker.is_open() {
            let unknown = match &self.worker {
                Worker::Unknown(why) => Some(why),
                _ => None,
            };
            unresolved.push(describe(self.record.pid, Role::Worker, unknown));
        }
        let mut terminals = vec![];
        for one in &self.candidates {
            let unknown = match &one.state {
                Program::Unknown(why) => Some(why),
                Program::Owned => None,
                Program::Gone | Program::Unrelated if one.unclear.is_some() => one.unclear.as_ref(),
                Program::Gone | Program::Unrelated => continue,
            };
            unresolved.push(describe(one.program.pid, Role::TerminalProgram, unknown));
            terminals.push(one.program.clone());
        }
        (unresolved, terminals)
    }
}

/// The programs of the terminals and what they started. The second part says why the system could
/// not list the processes.
async fn candidates(record: &Record) -> (Vec<Candidate>, Option<String>) {
    let mut candidates = vec![];
    for program in &record.terminals {
        candidates.push(Candidate {
            state: owner::program(program).await,
            program: program.clone(),
            unclear: None,
        });
    }
    // A session lives on without its first program. Without a time, the worker could not see the
    // processes either, so there is no point in looking.
    let is_root = |one: &Candidate| match one.state {
        Program::Owned => true,
        Program::Gone => TELLS_SESSIONS && one.program.started_at.is_some(),
        Program::Unrelated | Program::Unknown(_) => false,
    };
    let roots: Vec<_> = (0..candidates.len())
        .filter(|index| is_root(&candidates[*index]))
        .collect();
    if roots.is_empty() {
        return (candidates, None);
    }
    let all = match processes::all().await {
        Ok(all) => all,
        Err(error) => {
            for index in roots {
                let why = format!("its child processes could not be listed: {error}");
                candidates[index].unclear = Some(why);
            }
            return (
                candidates,
                Some(format!("process table unavailable: {error}")),
            );
        }
    };
    for index in roots {
        let root = candidates[index].program.clone();
        let own = all.iter().find(|one| one.id == root.pid);
        match own {
            // Another process has its number by now.
            Some(own) if Some(&own.started_at) != root.started_at.as_ref() => continue,
            None if !TELLS_SESSIONS => continue,
            _ => {}
        }
        for below in processes::below(&all, root.pid) {
            if candidates.iter().any(|one| one.program.pid == below.id) {
                continue;
            }
            // Without the first program, its number can have become the number of a new session.
            if own.is_none() {
                match membership(below.id, &root.id) {
                    Membership::Member => {}
                    Membership::Other => continue,
                    Membership::Unclear(why) => {
                        let why =
                            format!("session member {} cannot be identified: {why}", below.id);
                        candidates[index].unclear = Some(why);
                        continue;
                    }
                }
            }
            candidates.push(Candidate {
                program: TerminalProgram {
                    id: root.id.clone(),
                    pid: below.id,
                    started_at: Some(below.started_at.clone()),
                },
                state: Program::Owned,
                unclear: None,
            });
        }
    }
    (candidates, None)
}

enum Membership {
    Member,
    /// Gone, or of another terminal.
    Other,
    Unclear(String),
}

/// Whether a process comes from this terminal, whose name all its programs get.
fn membership(process: ProcessId, terminal: &Id) -> Membership {
    const NAME: &str = "PASEO_TERMINAL_ID=";
    let environment = match processes::environment(process) {
        Ok(Some(environment)) => environment,
        Ok(None) => return Membership::Other,
        Err(error) => return Membership::Unclear(format!("environment unreadable: {error}")),
    };
    let mut names = environment
        .iter()
        .filter_map(|entry| entry.strip_prefix(NAME));
    let mut any = false;
    if names.any(|name| {
        any = true;
        name == terminal.as_str()
    }) {
        Membership::Member
    } else if any {
        Membership::Other
    } else {
        // A program can have been started with an empty environment.
        Membership::Unclear("its environment carries no terminal id".into())
    }
}

/// It can have ended by itself in the meantime.
fn force(sent: rustix::io::Result<()>) {
    if let Err(error) = sent
        && error != Errno::SRCH
    {
        tracing::warn!(%error, "a process cannot be ended");
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    use super::super::processes::{Inspected, inspect};
    use super::super::record::tests::{program, record};
    use super::super::record::{MARKER, all, closing_path, folder, path_of, write};
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::starting::Start;

    /// Ends with the test, whatever happens.
    struct Child(std::process::Child, ProcessId);

    impl Child {
        fn start(script: &str, terminal: &str) -> Self {
            let mut child = Command::new("sh");
            child.args(["-c", script, MARKER, "worker-1"]);
            child.env("PASEO_TERMINAL_ID", terminal).process_group(0);
            let child = child.stdout(Stdio::piped()).start().unwrap();
            let id = i32::try_from(child.id()).unwrap().try_into().unwrap();
            Self(child, id)
        }

        async fn started_at(&self) -> String {
            match inspect(self.1).await {
                Inspected::Alive { started_at, .. } => started_at.unwrap(),
                other => panic!("{other:?}"),
            }
        }

        /// Collects the child in the background, as its parent would.
        fn collect(&mut self) -> tokio::task::JoinHandle<()> {
            let mut wait = std::mem::replace(&mut self.0, Command::new("true").start().unwrap());
            tokio::task::spawn_blocking(move || {
                wait.wait().unwrap();
            })
        }
    }

    impl Drop for Child {
        fn drop(&mut self) {
            let _ = kill_process_group(self.1.get(), Signal::KILL);
            let _ = self.0.wait();
        }
    }

    #[tokio::test]
    async fn a_worker_that_nobody_reaches_ends_with_its_programs() {
        let home = TestFolder::short();
        let home = &home.0;
        // `sh` stays because of the second command.
        let mut worker = Child::start("sleep 60; :", "");
        let mut shell = Child::start("sleep 61 & sleep 62; :", "t");
        let mut other = Child::start("sleep 63; :", "u");
        let mut record = record(home, "worker-1", worker.1);
        let started_at = shell.started_at().await;
        record.terminals = vec![
            program("t", shell.1, Some(&started_at)),
            // Its number has another process now.
            program("u", other.1, Some("Sat Jun 20 10:30:40 2020")),
        ];
        fs::create_dir_all(folder(home)).unwrap();
        write(&path_of(home, worker.1), &record).unwrap();
        let below = processes::all().await.unwrap();
        let below: Vec<_> = processes::below(&below, shell.1)
            .iter()
            .map(|one| one.id)
            .collect();
        assert!(below.len() >= 2, "{below:?}");

        let gone = [worker.collect(), shell.collect()];
        reap(home, GRACE, None).await.unwrap();
        for one in gone {
            one.await.unwrap();
        }
        for one in below {
            // Whoever adopted it may not have collected it yet.
            let left = inspect(one).await;
            let is_gone = matches!(&left, Inspected::Gone)
                || matches!(&left, Inspected::Alive { command: Some(command), .. } if command.contains("defunct"));
            assert!(is_gone, "{left:?}");
        }
        assert_eq!(other.0.try_wait().unwrap(), None);
        assert_eq!(all(home).unwrap(), Default::default());
    }

    #[tokio::test]
    async fn what_cannot_be_checked_is_left_alone_and_kept_for_later() {
        let home = TestFolder::new();
        let home = &home.0;
        let mut shell = Child::start("sleep 60; :", "t");
        let mut gone = Child::start("exit", "");
        gone.0.wait().unwrap();
        let mut record = record(home, "a", gone.1);
        record.terminals = vec![program("t", shell.1, None)];
        fs::create_dir_all(folder(home)).unwrap();
        write(&path_of(home, gone.1), &record).unwrap();

        let error = reap(home, GRACE, None).await.unwrap_err().to_string();
        let expected = format!(
            "Terminal cleanup was not confirmed.\nThese processes may still be running:\n  pid {} (terminal program): inspection failed (birth time unavailable)\nTheir record is kept; the next `paseo daemon stop` retries the cleanup.",
            shell.1
        );
        assert_eq!(error, expected);
        assert_eq!(shell.0.try_wait().unwrap(), None);
        assert_eq!(unconfirmed(home).unwrap().len(), 1);
        assert!(closing_path(home, &record.record_id).exists());

        shell.0.kill().unwrap();
        shell.0.wait().unwrap();
        reap(home, Duration::ZERO, None).await.unwrap();
        assert_eq!(unconfirmed(home).unwrap(), []);
        assert_eq!(all(home).unwrap(), Default::default());

        std::fs::write(path_of(home, shell.1), "{ not json").unwrap();
        let error = unconfirmed(home).unwrap_err().to_string();
        assert!(error.contains("These records cannot be read"), "{error}");
        assert!(reap(home, Duration::ZERO, None).await.is_err());
    }
}
