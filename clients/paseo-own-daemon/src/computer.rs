//! The real computer: a Mac or Linux.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, DirBuilder, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use rustix::io::Errno;
use rustix::process::{self as unix, Signal, WaitId, WaitIdOptions};
use rustix::time::{ClockId, clock_gettime};
use serde_json::Value;

use crate::home::Home;
use crate::lock::{Instance, Lock, Pid};
use crate::machine::{Launcher, Machine, Unreadable};

const LOG_LINES: usize = 30;

/// Sees one data folder and the processes. Every clone knows the daemons that the others launched.
#[derive(Debug, Clone)]
pub struct Computer {
    home: Home,
    program: PathBuf,
    variables: BTreeMap<OsString, OsString>,
    launched: Arc<Mutex<BTreeMap<i32, Launched>>>,
}

#[derive(Debug)]
enum Launched {
    Running,
    /// In words, such as `exit 1`.
    Ended(String),
}

impl Computer {
    /// `program` is the daemon, and it gets exactly these `variables`.
    pub fn new(home: Home, program: PathBuf, variables: BTreeMap<OsString, OsString>) -> Self {
        Self {
            home,
            program,
            variables,
            launched: Arc::default(),
        }
    }

    fn launched(&self) -> MutexGuard<'_, BTreeMap<i32, Launched>> {
        self.launched.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_file(&self) -> PathBuf {
        self.home.path().join("paseo.pid")
    }

    fn signal(&self, pid: Pid, signal: Signal) -> Result<(), String> {
        match unix::kill_process(raw(pid), signal) {
            Ok(()) | Err(Errno::SRCH) => Ok(()),
            Err(why) => Err(why.to_string()),
        }
    }

    /// Notices the end at once. Otherwise the process would still seem to be there.
    fn watch(&self, pid: Pid, mut child: Child) {
        let computer = self.clone();
        thread::spawn(move || {
            let ends = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
            while let Err(Errno::INTR) = unix::waitid(WaitId::Pid(raw(pid)), ends) {}
            let mut launched = computer.launched();
            // As in Paseo, a signal counts as exit 1.
            let code = child.wait().ok().and_then(|status| status.code());
            let ended = Launched::Ended(format!("exit {}", code.unwrap_or(1)));
            launched.insert(pid.number(), ended);
        });
    }
}

fn raw(pid: Pid) -> unix::Pid {
    unix::Pid::from_raw(pid.number()).expect("a number above zero")
}

impl Machine for Computer {
    fn read_lock(&self) -> Result<Option<String>, Unreadable> {
        match fs::read_to_string(self.lock_file()) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Unreadable),
        }
    }

    fn remove_lock(&mut self, of: &Instance) {
        let lock = self.read_lock().ok().flatten();
        if lock
            .and_then(|text| Lock::parse(&text))
            .map(|lock| lock.instance)
            == Some(of.clone())
        {
            // If this fails, the next daemon sees that this one is gone.
            let _ = fs::remove_file(self.lock_file());
        }
    }

    fn exists(&self, pid: Pid) -> bool {
        // Another user's process exists too, although it may not be signalled.
        matches!(unix::test_kill_process(raw(pid)), Ok(()) | Err(Errno::PERM))
    }

    fn ask_to_end(&mut self, pid: Pid) -> Result<(), String> {
        self.signal(pid, Signal::TERM)
    }

    fn own_pid(&self) -> Pid {
        Pid::new(unix::getpid().as_raw_nonzero().get()).expect("a number above zero")
    }

    fn boot_id(&self) -> Option<String> {
        let id = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        Some(id.trim().to_owned()).filter(|id| !id.is_empty())
    }

    fn booted_at(&self) -> Timestamp {
        let uptime = SignedDuration::try_from(self.uptime()).unwrap_or(SignedDuration::MAX);
        let booted = Timestamp::now().checked_sub(uptime);
        booted.unwrap_or(Timestamp::MIN)
    }

    fn uptime(&self) -> Duration {
        // Both go on while the computer sleeps.
        #[cfg(target_os = "linux")]
        let clock = ClockId::Boottime;
        #[cfg(not(target_os = "linux"))]
        let clock = ClockId::Monotonic;
        Duration::try_from(clock_gettime(clock)).unwrap_or_default()
    }

    fn wait(&mut self, time: Duration) {
        thread::sleep(time);
    }
}

impl Launcher for Computer {
    fn launch(&mut self) -> Result<Pid, String> {
        let home = self.home.path();
        let made = DirBuilder::new().recursive(true).mode(0o700).create(home);
        made.map_err(|error| error.to_string())?;
        // Some disks know no permissions.
        let _ = fs::set_permissions(home, Permissions::from_mode(0o700));
        let child = Command::new(&self.program)
            // This folder stays, also when the one in which the app was started goes away.
            .current_dir(home)
            .env_clear()
            .envs(&self.variables)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Ctrl+C in a terminal with the app is not for the daemon.
            .process_group(0)
            .spawn()
            .map_err(|error| error.to_string())?;
        let pid = i32::try_from(child.id()).ok().and_then(Pid::new);
        let pid = pid.expect("a number above zero");
        self.launched().insert(pid.number(), Launched::Running);
        self.watch(pid, child);
        Ok(pid)
    }

    fn ended(&mut self, child: Pid) -> Option<String> {
        match self.launched().get(&child.number())? {
            Launched::Running => None,
            Launched::Ended(how) => Some(how.clone()),
        }
    }

    fn kill(&mut self, child: Pid) {
        // While this holds the list, the number cannot go to another process.
        let launched = self.launched();
        if let Some(Launched::Running) = launched.get(&child.number()) {
            // The only thing that can go wrong is that it has ended.
            let _ = self.signal(child, Signal::KILL);
        }
    }

    fn log(&self) -> (PathBuf, String) {
        let home = self.home.path();
        let settings = fs::read_to_string(home.join("config.json")).unwrap_or_default();
        let settings: Value = serde_json::from_str(&settings).unwrap_or_default();
        let chosen = settings.pointer("/log/file/path").and_then(Value::as_str);
        let chosen = chosen.filter(|path| !path.is_empty());
        let path = home.join(chosen.unwrap_or("daemon.log"));
        let text = fs::read(&path).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        let lines: Vec<_> = text.split('\n').collect();
        let last = lines.len().saturating_sub(LOG_LINES);
        (path, lines[last..].join("\n"))
    }
}
