//! Starts a daemon that outlives this command.

use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use rustix::process::{Signal, kill_process};
use serde_json::{Map, json};
use tokio::process::{Child, Command};
use tokio::signal::unix::{SignalKind, signal};
use tokio::time::{Instant, sleep, timeout};

use super::client::{NOT_READY, not_ready};
use super::failure::Failure;
use super::{Outcome, PAUSE, quoted};
use crate::adapters::files;
use crate::adapters::lock_file::Instance;
use crate::adapters::program::How;
use crate::adapters::starting::Start;
use crate::config::{SETTINGS_IN_VARIABLES, log_of};
use crate::terminal_worker::processes::{ProcessId, kill_tree};

/// The first argument of a daemon that starts in the background.
pub const BACKGROUND: &str = "background";
/// How long a daemon may take to end when its start was given up.
const GRACE: Duration = Duration::from_secs(15);
/// How much of the log an error shows.
const LINES: usize = 30;

pub async fn start(home: &Path, limit: Duration) -> Result<Outcome, Failure> {
    if let Some(daemon) = Instance::running(home)? {
        return Ok(outcome(home, &daemon, false));
    }
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    files::private_folder(home)?;
    let mut child = launch(home).map_err(|error| failed(home, &error.to_string()))?;
    let ready = tokio::select! {
        ready = wait_until_ready(home, &mut child, limit) => ready,
        _ = terminate.recv() => Err(Failure::unknown("This operation was aborted")),
        _ = interrupt.recv() => Err(Failure::unknown("This operation was aborted")),
    };
    if matches!(&ready, Err(failure) if failure.code != NOT_READY) {
        give_up(&mut child).await?;
    }
    ready
}

fn outcome(home: &Path, daemon: &Instance, is_new: bool) -> Outcome {
    let log = log_of(home);
    let (action, begin) = match is_new {
        true => ("started", "Started"),
        false => ("already_running", "Already running"),
    };
    let (pid, listen) = (daemon.pid(), &daemon.listen);
    let place = match listen {
        Some(listen) => format!("listening on {listen}"),
        None => "not ready".into(),
    };
    Outcome {
        data: Map::from_iter([
            ("action".into(), json!(action)),
            ("home".into(), json!(home)),
            ("pid".into(), json!(pid)),
            ("listen".into(), json!(listen)),
            ("logPath".into(), json!(log)),
        ]),
        id: pid.to_string(),
        text: format!("{begin}: PID {pid}, {place}\nLogs: {}", log.display()),
    }
}

/// It starts in its data folder, which stays, unlike the folder where the user is now.
fn launch(home: &Path) -> std::io::Result<Child> {
    let mut command = Command::new(std::env::current_exe()?);
    for name in SETTINGS_IN_VARIABLES {
        command.env_remove(name);
    }
    command
        .arg0("Paseo Supervisor")
        .arg(BACKGROUND)
        .env_remove("PASEO_HOST")
        .env_remove("PASEO_DESKTOP_MANAGED")
        .env("PASEO_HOME", home)
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .start()
}

async fn wait_until_ready(
    home: &Path,
    child: &mut Child,
    limit: Duration,
) -> Result<Outcome, Failure> {
    let deadline = Instant::now() + limit;
    let pid = child.id().and_then(|pid| i32::try_from(pid).ok());
    loop {
        // Looked at first, so that a daemon that ended has written everything.
        let ended = child.try_wait()?;
        let daemon = Instance::running(home)?;
        if let Some(daemon) = &daemon {
            let is_new = Some(daemon.pid()) == pid;
            // Somebody else started one at the same time.
            if !is_new || (daemon.listen.is_some() && ended.is_none()) {
                return Ok(outcome(home, daemon, is_new));
            }
        }
        if let Some(status) = ended {
            return Err(failed(home, &told(status)));
        }
        if Instant::now() >= deadline {
            return Err(match daemon {
                Some(daemon) => not_ready(home, &daemon),
                None => without_lock(home, pid.unwrap_or_default()),
            });
        }
        sleep(PAUSE).await;
    }
}

/// A process that a signal ended has no code.
fn told(status: ExitStatus) -> String {
    match How::from(status) {
        How::Code(code) => format!("exit {code}"),
        _ => "exit 1".into(),
    }
}

fn failed(home: &Path, why: &str) -> Failure {
    let path = log_of(home);
    let log = std::fs::read(&path).unwrap_or_default();
    let log = String::from_utf8_lossy(&log);
    let lines: Vec<_> = log.split('\n').collect();
    let last = lines[lines.len().saturating_sub(LINES)..].join("\n");
    let path = path.display();
    let message = format!("Daemon failed to start ({why}). Logs: {path}\n{last}");
    Failure::new("DAEMON_START_FAILED", message)
}

fn without_lock(home: &Path, pid: i32) -> Failure {
    let message = format!(
        "Supervisor PID {pid} remains running but has not published its lock for {}. Logs: {}. Check paseo-daemon status --home {quoted}. Stop with paseo-daemon stop --home {quoted} once its lock is published, or signal this PID.",
        home.display(),
        log_of(home).display(),
        quoted = quoted(home),
    );
    Failure::new(NOT_READY, message)
}

/// Nobody wants the daemon that did not get ready.
async fn give_up(child: &mut Child) -> std::io::Result<()> {
    let pid = child.id().and_then(|pid| i32::try_from(pid).ok());
    // Without a number it has ended.
    let Some(pid) = pid.and_then(|pid| ProcessId::try_from(pid).ok()) else {
        return Ok(());
    };
    // An error means that it is gone.
    let _ = kill_process(pid.get(), Signal::TERM);
    if timeout(GRACE, child.wait()).await.is_err() {
        kill_tree(pid).await?;
        child.wait().await?;
    }
    Ok(())
}
