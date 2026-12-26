//! What the rules need from the computer. The app has one for the real one, the tests a made-up one.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use jiff::Timestamp;

use crate::lock::{Instance, Pid};

/// The lock file is there, but it doesn't name a daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreadable;

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Cannot read daemon state")
    }
}

impl std::error::Error for Unreadable {}

pub trait Machine {
    /// The text of the lock file. `None` if there is no file.
    fn read_lock(&self) -> Result<Option<String>, Unreadable>;
    /// Removes the lock file if it still names this daemon.
    fn remove_lock(&mut self, of: &Instance);
    /// Also true for a process of another user.
    fn exists(&self, pid: Pid) -> bool;
    /// Asks the process to end, with SIGTERM. A process that has ended is no failure.
    fn ask_to_end(&mut self, pid: Pid) -> Result<(), String>;
    fn own_pid(&self) -> Pid;
    /// Only Linux has one.
    fn boot_id(&self) -> Option<String>;
    fn booted_at(&self) -> Timestamp;
    /// How long the computer has been running. It never goes back, unlike the clock.
    fn uptime(&self) -> Duration;
    fn wait(&mut self, time: Duration);
}

/// A computer on which the app can start the daemon.
pub trait Launcher: Machine {
    /// Starts the daemon in its data folder, apart from the app, so that it can outlive it. The
    /// error is why there is no such process.
    fn launch(&mut self) -> Result<Pid, String>;
    /// How this process that the app launched has ended, such as `exit 1`. `None` while it runs.
    fn ended(&mut self, child: Pid) -> Option<String>;
    /// Ends a launched process at once, with SIGKILL.
    fn kill(&mut self, child: Pid);
    /// The daemon's log file and its last 30 lines.
    fn log(&self) -> (PathBuf, String);
}
