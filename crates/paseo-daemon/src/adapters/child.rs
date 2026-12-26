//! What providers share about running a program: ending everything it started, and matching its
//! replies to requests.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rustix::process::{
    Pid, Signal, WaitId, WaitIdOptions, kill_process, kill_process_group, test_kill_process_group,
    waitid,
};
use serde_json::Value;
use tokio::sync::oneshot;

use crate::adapters::starting::Start;

pub fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change behind these locks is a single step, so the value is whole after a panic.
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A program that leads its own process group, and everything it started, in that group or not.
///
/// On macOS, Codex runs each command in a group of its own, and the command outlives Codex. So the
/// program's descendants are looked up while it still runs, which is the only time they can be
/// found.
pub struct ProcessGroup {
    leader: Pid,
    descendants: Mutex<Vec<Process>>,
    /// Set once the group is empty, because the system may then give its id to someone else.
    gone: AtomicBool,
}

impl ProcessGroup {
    /// `leader` was started with `process_group(0)`.
    pub fn new(leader: Pid) -> Self {
        Self {
            leader,
            descendants: Mutex::default(),
            gone: AtomicBool::new(false),
        }
    }

    pub fn leader(&self) -> Pid {
        self.leader
    }

    /// Whether the program itself has ended, even if nobody was told yet. What it started may go
    /// on. This leaves its result for whoever waits for it.
    pub fn leader_has_ended(&self) -> bool {
        let look = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        // Without a result to wait for, somebody has taken it already.
        !matches!(waitid(WaitId::Pid(self.leader), look), Ok(None))
    }

    /// Notes whether anything is left in the group.
    fn alive(&self, signaled: rustix::io::Result<()>) -> bool {
        if signaled.is_err() {
            self.gone.store(true, Ordering::Release);
        }
        signaled.is_ok()
    }

    fn is_gone(&self) -> bool {
        self.gone.load(Ordering::Acquire)
    }

    /// Call this before anything that makes the program end.
    pub fn note_descendants(&self) {
        if self.is_gone() {
            return;
        }
        let found = descendants_of(self.leader, &running_processes());
        let mut known = lock(&self.descendants);
        for process in found {
            if !known.contains(&process) {
                known.push(process);
            }
        }
    }

    /// Asks everything to end by itself.
    pub fn ask_to_end(&self) {
        self.note_descendants();
        if !self.is_gone() {
            self.alive(kill_process_group(self.leader, Signal::TERM));
        }
        for process in &*lock(&self.descendants) {
            // Many of them are in the group, and have heard it already.
            let _ = kill_process(process.id, Signal::TERM);
        }
    }

    /// Ends everything at once.
    pub fn kill(&self) {
        self.note_descendants();
        if !self.is_gone() {
            self.alive(kill_process_group(self.leader, Signal::KILL));
        }
        self.kill_descendants();
    }

    fn kill_descendants(&self) {
        let known = std::mem::take(&mut *lock(&self.descendants));
        if known.is_empty() {
            return;
        }
        // The start time shows that an id still belongs to the same process.
        for process in running_processes() {
            if known.contains(&process)
                && let Err(error) = kill_process(process.id, Signal::KILL)
            {
                tracing::debug!(%error, "a provider's command ended by itself");
            }
        }
    }

    /// Waits for the program to end by itself, and ends what is left after `limit`.
    pub async fn wait_until_gone(&self, limit: Duration) {
        let over = async {
            while !self.is_gone() && self.alive(test_kill_process_group(self.leader)) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        if tokio::time::timeout(limit, over).await.is_err() {
            self.kill();
        } else {
            self.kill_descendants();
        }
    }
}

#[derive(Clone, Debug)]
struct Process {
    id: Pid,
    parent: i32,
    started: String,
}

/// The parent is left out, because it changes when the parent ends.
impl PartialEq for Process {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.started == other.started
    }
}

/// Empty if `ps` cannot run. The group is still ended then.
fn running_processes() -> Vec<Process> {
    let listing = std::process::Command::new("ps")
        .args(["-axo", "pid=,ppid=,lstart="])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .start()
        .and_then(std::process::Child::wait_with_output);
    match listing {
        Ok(listing) => {
            let text = String::from_utf8_lossy(&listing.stdout);
            text.lines().filter_map(parse_process).collect()
        }
        Err(error) => {
            tracing::warn!(%error, "running processes cannot be listed");
            vec![]
        }
    }
}

fn parse_process(line: &str) -> Option<Process> {
    let mut words = line.split_whitespace();
    let id = Pid::from_raw(words.next()?.parse().ok()?)?;
    let parent = words.next()?.parse().ok()?;
    let started = words.collect::<Vec<_>>().join(" ");
    Some(Process {
        id,
        parent,
        started,
    })
}

fn descendants_of(root: Pid, processes: &[Process]) -> Vec<Process> {
    let mut found: Vec<Process> = vec![];
    let mut parents = vec![root];
    while let Some(parent) = parents.pop() {
        for process in processes {
            let new = process.parent == parent.as_raw_nonzero().get()
                && process.id != root
                && !found.contains(process);
            if new {
                parents.push(process.id);
                found.push(process.clone());
            }
        }
    }
    found
}

/// Why a request got no result.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Refusal {
    #[error("{message}")]
    Refused { code: i64, message: String },
    #[error("the program ended")]
    Ended,
    /// It ended while somebody waited. This says how.
    #[error("{0}")]
    Lost(String),
    #[error("no answer in time")]
    TimedOut,
}

/// Requests that wait for a reply, by number.
#[derive(Default)]
pub struct Replies(Mutex<Waiting>);

#[derive(Default)]
struct Waiting {
    last: u64,
    senders: HashMap<u64, oneshot::Sender<Result<Value, Refusal>>>,
    /// Set once the program is gone, so that a late request fails instead of waiting forever.
    closed: bool,
}

pub struct Reply(oneshot::Receiver<Result<Value, Refusal>>);

impl Replies {
    pub fn expect(&self) -> Result<(u64, Reply), Refusal> {
        let mut waiting = lock(&self.0);
        if waiting.closed {
            return Err(Refusal::Ended);
        }
        let (sender, receiver) = oneshot::channel();
        waiting.last += 1;
        let id = waiting.last;
        waiting.senders.insert(id, sender);
        Ok((id, Reply(receiver)))
    }

    pub fn deliver(&self, id: u64, answer: Result<Value, Refusal>) {
        // Whoever asked may have stopped waiting.
        if let Some(sender) = lock(&self.0).senders.remove(&id) {
            drop(sender.send(answer));
        }
    }

    /// Whether somebody waits for an answer.
    pub fn are_expected(&self) -> bool {
        !lock(&self.0).senders.is_empty()
    }

    /// `why` is for those who wait now. Whoever comes later hears [`Refusal::Ended`].
    pub fn close(&self, why: &Refusal) {
        let mut waiting = lock(&self.0);
        waiting.closed = true;
        for (_, sender) in waiting.senders.drain() {
            drop(sender.send(Err(why.clone())));
        }
    }
}

impl Reply {
    pub async fn wait(self, limit: Duration) -> Result<Value, Refusal> {
        match tokio::time::timeout(limit, self.0).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(Refusal::Ended),
            Err(_) => Err(Refusal::TimedOut),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descendants_are_found_through_every_generation() {
        let listing = "  1   0 Thu Dec 24 05:00:00 2026\n 10   1 Thu Dec 24 06:00:00 2026\n \
                       11  10 Thu Dec 24 06:00:01 2026\n 12  11 Thu Dec 24 06:00:02 2026\n \
                       20   1 Thu Dec 24 06:00:03 2026\n";
        let processes: Vec<_> = listing.lines().filter_map(parse_process).collect();
        let found = descendants_of(Pid::from_raw(10).unwrap(), &processes);
        let ids: Vec<_> = found.iter().map(|p| p.id.as_raw_nonzero().get()).collect();
        assert_eq!(ids, [11, 12]);
    }

    #[test]
    fn a_reused_id_is_another_process() {
        let before = parse_process("11 10 Thu Dec 24 06:00:01 2026").unwrap();
        let orphaned = parse_process("11 1 Thu Dec 24 06:00:01 2026").unwrap();
        let reused = parse_process("11 1 Thu Dec 24 07:30:00 2026").unwrap();
        assert_eq!(before, orphaned);
        assert_ne!(before, reused);
    }

    #[tokio::test]
    async fn an_end_is_seen_before_anybody_waits_for_the_program() {
        let mut child = tokio::process::Command::new("sleep")
            .arg("60")
            .process_group(0)
            .start()
            .unwrap();
        let id = Pid::from_raw(child.id().unwrap().cast_signed()).unwrap();
        let group = ProcessGroup::new(id);
        assert!(!group.leader_has_ended());
        kill_process(id, Signal::KILL).unwrap();
        let seen = async {
            while !group.leader_has_ended() {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), seen)
            .await
            .unwrap();
        // The result is still there.
        assert!(!child.wait().await.unwrap().success());
        assert!(group.leader_has_ended());
    }

    #[tokio::test]
    async fn a_request_after_the_end_fails_at_once() {
        let replies = Replies::default();
        let (id, reply) = replies.expect().unwrap();
        replies.deliver(id, Ok(1.into()));
        assert_eq!(reply.wait(Duration::from_secs(1)).await, Ok(1.into()));
        let (_, open) = replies.expect().unwrap();
        replies.close(&Refusal::Ended);
        let ended = open.wait(Duration::from_secs(1)).await;
        assert_eq!(ended, Err(Refusal::Ended));
        assert!(replies.expect().is_err());
    }
}
