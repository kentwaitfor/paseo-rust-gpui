//! Starting the daemon and waiting until it can be reached.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use crate::lock::{Lock, Pid};
use crate::machine::{Launcher, Unreadable};
use crate::own::{OwnDaemon, running};

const LOOK_PAUSE: Duration = Duration::from_millis(100);
const TIME_TO_START: Duration = Duration::from_secs(30);
/// A slow daemon gets more time after that, and the app looks less often.
const MORE_TIME: Duration = Duration::from_secs(120);
const LONG_PAUSE: Duration = Duration::from_secs(1);
const TIME_TO_END: Duration = Duration::from_secs(15);

/// How to reach a daemon that is ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub server_id: String,
    /// What its computer calls itself.
    pub host_name: String,
    pub address: Address,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    /// Its socket for the user who runs it. It needs no password, and the app prefers it.
    Owner(String),
    Listen(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotStarted {
    /// It ended, or could not even start.
    Failed {
        why: String,
        log: PathBuf,
        lines: String,
    },
    Unreadable,
    StillStarting,
    Stopped,
    NoServerId,
    NoAddress,
}

impl fmt::Display for NotStarted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Failed { why, log, lines } => {
                let log = log.display();
                return write!(f, "Daemon failed to start ({why}). Logs: {log}\n{lines}");
            }
            Self::Unreadable => return Unreadable.fmt(f),
            Self::StillStarting => "The local daemon is still starting. Wait a moment and retry.",
            Self::Stopped => "The local daemon stopped before startup completed.",
            Self::NoServerId => "Desktop daemon did not return a server id.",
            Self::NoAddress => "Desktop daemon did not return a listen address.",
        })
    }
}

impl std::error::Error for NotStarted {}

impl From<Unreadable> for NotStarted {
    fn from(_: Unreadable) -> Self {
        Self::Unreadable
    }
}

impl OwnDaemon {
    /// Uses the daemon that runs in the folder, whoever started it, or starts one. It returns when
    /// the daemon can be reached, which can take two and a half minutes.
    pub fn start(&self, machine: &mut impl Launcher) -> Result<Ready, NotStarted> {
        let mut found = match running(machine)? {
            Some(lock) => Some(lock),
            None => self.launch(machine)?,
        };
        let deadline = machine.uptime() + MORE_TIME;
        loop {
            match found {
                None => return Err(NotStarted::Stopped),
                Some(lock) if lock.listen.is_some() => return ready(lock),
                Some(_) if machine.uptime() >= deadline => return Err(NotStarted::StillStarting),
                Some(_) => machine.wait(LONG_PAUSE),
            }
            found = running(machine)?;
        }
    }

    /// The daemon in the folder afterwards. It may still be starting, and it may be another one that
    /// was faster.
    fn launch(&self, machine: &mut impl Launcher) -> Result<Option<Lock>, NotStarted> {
        let child = match machine.launch() {
            Ok(child) => child,
            Err(why) => return Err(failed(why, machine)),
        };
        let deadline = machine.uptime() + TIME_TO_START;
        loop {
            // Whoever ended may have written the file before, so this comes first.
            let ended = machine.ended(child);
            let found = match running(machine) {
                Ok(found) => found,
                Err(why) => {
                    end(child, machine);
                    return Err(why.into());
                }
            };
            if let Some(lock) = found
                && (!self.started(child, &lock) || lock.listen.is_some())
            {
                return Ok(Some(lock));
            }
            if let Some(why) = ended {
                return Err(failed(why, machine));
            }
            if machine.uptime() >= deadline {
                return Ok(running(machine)?);
            }
            machine.wait(LOOK_PAUSE);
        }
    }
}

fn failed(why: String, machine: &impl Launcher) -> NotStarted {
    let (log, lines) = machine.log();
    NotStarted::Failed { why, log, lines }
}

/// Only for the process that was just started, and only while it runs.
fn end(child: Pid, machine: &mut impl Launcher) {
    if machine.ended(child).is_some() {
        return;
    }
    // Then it gets the harder signal below.
    let _ = machine.ask_to_end(child);
    let deadline = machine.uptime() + TIME_TO_END;
    while machine.ended(child).is_none() {
        if machine.uptime() >= deadline {
            machine.kill(child);
            return;
        }
        machine.wait(LOOK_PAUSE);
    }
}

fn ready(lock: Lock) -> Result<Ready, NotStarted> {
    let text = |text: Option<String>| {
        let text = text?.trim().to_owned();
        (!text.is_empty()).then_some(text)
    };
    let server_id = text(lock.server_id).ok_or(NotStarted::NoServerId)?;
    let owner = lock.owner_endpoint.map(Address::Owner);
    let address = owner.or_else(|| text(lock.listen).map(Address::Listen));
    Ok(Ready {
        server_id,
        host_name: lock.host_name,
        address: address.ok_or(NotStarted::NoAddress)?,
    })
}
