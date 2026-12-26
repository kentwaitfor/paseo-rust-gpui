//! `paseo.pid`: says which daemon owns a data folder, and where it listens. Paseo's command and
//! desktop app read it, and an installed Paseo respects it.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use rustix::process::{Pid, getuid, test_kill_process};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::files;
use super::owner_socket::NOTICE;

/// Another program can be writing the file at the same moment.
const READS: usize = 10;
const READ_PAUSE: Duration = Duration::from_millis(50);
/// How many seconds the time of the last boot can be off.
const BOOT_TOLERANCE: i64 = 5;

#[derive(Debug, thiserror::Error)]
pub enum LockError {
    #[error("Another Paseo daemon is already running (PID {pid}, started {started_at})")]
    Taken { pid: i32, started_at: String },
    #[error("Cannot read daemon state at {0}")]
    Unreadable(PathBuf),
    #[error("the lock file belongs to another daemon now")]
    Lost,
    #[error("the lock file cannot be used: {0}")]
    Io(#[from] io::Error),
}

/// Who wrote a lock file. Process number and time together name one daemon.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Owner {
    pid: i32,
    started_at: String,
    boot_id: Option<String>,
}

/// What a lock file says about the daemon that wrote it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    #[serde(flatten)]
    owner: Owner,
    pub hostname: Option<String>,
    /// `None` while the daemon is not ready.
    pub listen: Option<String>,
    pub owner_endpoint: Option<String>,
    pub server_id: Option<String>,
    #[serde(default)]
    pub desktop_managed: bool,
}

impl Instance {
    /// It can be from a daemon that is gone.
    pub fn last(home: &Path) -> Result<Option<Self>, LockError> {
        read_all(&path_in(home))
    }

    pub fn running(home: &Path) -> Result<Option<Self>, LockError> {
        let daemon = Self::last(home)?.filter(Self::is_running);
        Ok(daemon.map(|daemon| daemon.with_socket_of_worker(home)))
    }

    /// A supervisor that kept running while Paseo was updated does not know the user's own socket. Then the worker says
    /// where it is.
    fn with_socket_of_worker(mut self, home: &Path) -> Self {
        let is_known = self
            .owner_endpoint
            .as_ref()
            .is_some_and(|at| !at.is_empty());
        if is_known || self.listen.is_none() || self.server_id.is_none() {
            return self;
        }
        let said = files::read_optional(&home.join(NOTICE)).ok().flatten();
        let said = said.and_then(|text| serde_json::from_str::<WorkerNotice>(&text).ok());
        let said = said.filter(|said| {
            said.supervisor_pid == self.pid()
                && Some(&said.server_id) == self.server_id.as_ref()
                && said.worker.is_running()
        });
        self.owner_endpoint = said.map(|said| said.owner_endpoint);
        self
    }

    pub fn is_running(&self) -> bool {
        self.owner.is_running()
    }

    /// Whether both are from the same start of a daemon.
    pub fn is_same(&self, other: &Self) -> bool {
        self.pid() == other.pid() && self.started_at() == other.started_at()
    }

    pub fn pid(&self) -> i32 {
        self.owner.pid
    }

    pub fn started_at(&self) -> &str {
        &self.owner.started_at
    }

    /// Deletes the file if it is still that of this daemon, which is gone.
    pub fn forget(&self, home: &Path) {
        if matches!(Self::last(home), Ok(Some(now)) if now.is_same(self)) {
            // If this fails, the next daemon sees that this one is gone.
            let _ = fs::remove_file(path_in(home));
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkerNotice {
    #[serde(flatten)]
    worker: Owner,
    supervisor_pid: i32,
    server_id: String,
    owner_endpoint: String,
}

/// Where clients reach a daemon that is ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub listen: String,
    pub server_id: String,
    /// The user's own socket, if it could be opened.
    pub owner: Option<String>,
}

/// This process owns the data folder while the file says so.
#[derive(Debug)]
pub struct LockFile {
    path: PathBuf,
    owner: Owner,
    fields: Map<String, Value>,
}

impl LockFile {
    /// Waits a moment if the file is being written, so it must not run on a busy thread.
    pub fn acquire(home: &Path, host_name: &str, desktop: bool) -> Result<Self, LockError> {
        let path = path_in(home);
        if let Some(owner) = read(&path)? {
            if owner.is_running() {
                return Err(taken(owner));
            }
            // Another daemon can have found the same abandoned file.
            if read(&path)?.as_ref() != Some(&owner) {
                return Err(LockError::Lost);
            }
            fs::remove_file(&path)?;
        } else if fs::metadata(&path).is_ok_and(|file| file.len() == 0) {
            fs::remove_file(&path)?;
        }
        let owner = Owner {
            pid: rustix::process::getpid().as_raw_nonzero().get(),
            started_at: format!("{:.3}", Timestamp::now()),
            boot_id: boot_id(),
        };
        let mut fields = Map::from_iter([
            ("pid".into(), json!(owner.pid)),
            ("startedAt".into(), json!(owner.started_at)),
            ("hostname".into(), json!(host_name)),
            ("uid".into(), json!(getuid().as_raw())),
            ("listen".into(), Value::Null),
            ("heartbeat".into(), json!(true)),
        ]);
        if let Some(id) = &owner.boot_id {
            fields.insert("bootId".into(), json!(id));
        }
        if desktop {
            fields.insert("desktopManaged".into(), json!(true));
        }
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path);
        match file {
            Ok(mut file) => file.write_all(
                serde_json::to_string(&fields)
                    .map_err(io::Error::from)?
                    .as_bytes(),
            )?,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(read(&path)?.map_or(LockError::Lost, taken));
            }
            Err(error) => return Err(error.into()),
        }
        Ok(Self {
            path,
            owner,
            fields,
        })
    }

    /// The process of the daemon that uses a data folder now. Changes nothing there.
    pub fn user_of(home: &Path) -> Result<Option<i32>, LockError> {
        Ok(Instance::running(home)?.map(|daemon| daemon.pid()))
    }

    /// Says where the daemon listens. `None` while it does not.
    pub fn publish(&self, endpoints: Option<&Endpoints>) -> Result<(), LockError> {
        self.check()?;
        let mut fields = self.fields.clone();
        fields.insert("serverId".into(), json!(endpoints.map(|at| &at.server_id)));
        if let Some(at) = endpoints {
            fields.insert("listen".into(), json!(at.listen));
            if let Some(owner) = &at.owner {
                fields.insert("ownerEndpoint".into(), json!(owner));
            }
        }
        let text = serde_json::to_string(&fields).map_err(io::Error::from)?;
        Ok(files::write_private(&self.path, &text)?)
    }

    /// Shows others that this daemon is alive.
    pub fn refresh(&self) -> Result<(), LockError> {
        self.check()?;
        let file = File::options().write(true).open(&self.path)?;
        Ok(file.set_modified(SystemTime::now())?)
    }

    fn check(&self) -> Result<(), LockError> {
        match read(&self.path)? {
            Some(owner) if owner == self.owner => Ok(()),
            _ => Err(LockError::Lost),
        }
    }
}

impl Drop for LockFile {
    fn drop(&mut self) {
        if self.check().is_ok() {
            // If this fails, the next daemon sees that this one is gone.
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Owner {
    /// A process number alone is not enough: after a restart of the machine it can belong to
    /// any program.
    fn is_running(&self) -> bool {
        let this_boot = match (&self.boot_id, boot_id()) {
            (Some(id), Some(now)) => *id == now,
            _ => started_since_boot(&self.started_at),
        };
        this_boot && process_exists(self.pid)
    }
}

fn taken(owner: Owner) -> LockError {
    LockError::Taken {
        pid: owner.pid,
        started_at: owner.started_at,
    }
}

fn path_in(home: &Path) -> PathBuf {
    home.join("paseo.pid")
}

fn read(path: &Path) -> Result<Option<Owner>, LockError> {
    Ok(read_all(path)?.map(|daemon| daemon.owner))
}

fn read_all(path: &Path) -> Result<Option<Instance>, LockError> {
    let mut empty = false;
    for _ in 0..READS {
        match files::read_optional(path) {
            Ok(None) => return Ok(None),
            Ok(Some(text)) => {
                if let Ok(daemon) = serde_json::from_str::<Instance>(&text)
                    && daemon.pid() > 0
                {
                    return Ok(Some(daemon));
                }
                empty = text.is_empty();
            }
            Err(_) => empty = false,
        }
        sleep(READ_PAUSE);
    }
    // A daemon writes right after it makes the file, so this one stopped in between.
    if empty {
        Ok(None)
    } else {
        Err(LockError::Unreadable(path.into()))
    }
}

fn process_exists(pid: i32) -> bool {
    Pid::from_raw(pid).is_some_and(|pid| {
        // A process of another user exists too, although it may not be signalled.
        !matches!(test_kill_process(pid), Err(error) if error != rustix::io::Errno::PERM)
    })
}

/// Linux names each boot.
pub fn boot_id() -> Option<String> {
    let id = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(id.trim().to_owned()).filter(|id| !id.is_empty())
}

pub fn started_since_boot(started_at: &str) -> bool {
    let Ok(started) = started_at.parse::<Timestamp>() else {
        return true;
    };
    // On a Mac this clock starts with the machine. Linux has the name of the boot instead.
    let running = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic).tv_sec;
    let age = Timestamp::now().as_second() - started.as_second();
    age <= running + BOOT_TOLERANCE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    fn saved(folder: &TestFolder) -> Value {
        let text = fs::read_to_string(folder.0.join("paseo.pid")).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn one_daemon_owns_a_folder_and_says_where_it_listens() {
        let folder = TestFolder::new();
        let lock = LockFile::acquire(&folder.0, "h", false).unwrap();
        let second = LockFile::acquire(&folder.0, "h", false).unwrap_err();
        assert!(second.to_string().starts_with("Another Paseo daemon"));
        assert_eq!(saved(&folder)["listen"], Value::Null);
        let endpoints = Endpoints {
            listen: "l".into(),
            server_id: "s".into(),
            owner: Some("o".into()),
        };
        lock.publish(Some(&endpoints)).unwrap();
        lock.refresh().unwrap();
        let now = saved(&folder);
        assert_eq!(
            (&now["listen"], &now["ownerEndpoint"]),
            (&json!("l"), &json!("o"))
        );
        lock.publish(None).unwrap();
        let now = saved(&folder);
        assert_eq!(
            (&now["listen"], now.get("ownerEndpoint")),
            (&Value::Null, None)
        );
        drop(lock);
        assert!(!folder.0.join("paseo.pid").exists());
    }

    #[test]
    fn an_abandoned_lock_is_taken_over_and_a_lost_one_is_left_alone() {
        let folder = TestFolder::new();
        let path = folder.0.join("paseo.pid");
        let own = std::process::id();
        // This process runs, but no process is older than the machine's last start.
        let old = json!({ "pid": own, "startedAt": "2001-01-01T00:00:00.000Z", "bootId": "old" });
        for abandoned in [old.to_string(), String::new()] {
            fs::write(&path, abandoned).unwrap();
            let lock = LockFile::acquire(&folder.0, "h", true).unwrap();
            assert_eq!(saved(&folder)["desktopManaged"], json!(true));
            drop(lock);
        }
        let lock = LockFile::acquire(&folder.0, "h", false).unwrap();
        fs::write(&path, json!({ "pid": 1, "startedAt": "x" }).to_string()).unwrap();
        assert!(matches!(lock.publish(None), Err(LockError::Lost)));
        assert!(matches!(lock.refresh(), Err(LockError::Lost)));
        drop(lock);
        assert_eq!(saved(&folder)["pid"], json!(1));
    }
}
