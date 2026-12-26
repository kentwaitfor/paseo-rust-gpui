//! Stops a daemon and says so only once it is gone.

use std::path::Path;
use std::time::Duration;

use rustix::io::Errno;
use rustix::process::{Signal, kill_process};
use serde_json::{Map, json};
use tokio::time::{Instant, sleep};

use super::client::{Client, REPLACED};
use super::failure::Failure;
use super::options::How;
use super::{Outcome, PAUSE};
use crate::adapters::lock_file::Instance;
use crate::lifecycle::TerminalFate;
use crate::terminal_worker::processes::{ProcessId, kill_tree};
use crate::terminal_worker::{GRACE, reap};

pub async fn stop(home: &Path, limit: Duration, how: How) -> Result<Outcome, Failure> {
    let deadline = Instant::now() + limit;
    let last = Instance::last(home)?;
    let Some(daemon) = last.as_ref().filter(|daemon| daemon.is_running()) else {
        if let Some(gone) = &last {
            gone.forget(home);
        }
        // The last daemon can have left them on purpose.
        end_terminals(home, how, GRACE).await?;
        let pid = last.map(|gone| gone.pid());
        return Ok(outcome(home, "not_running", pid, false, false));
    };
    let pid = ProcessId::try_from(daemon.pid());
    let pid = pid.ok().filter(|pid| i32::from(*pid) > 1);
    let pid = pid.ok_or_else(|| Failure::unknown("Refusing to stop invalid supervisor PID"))?;
    match how {
        How::WithoutTerminals => ask(home, daemon, limit).await?,
        How::Asked | How::Forced(_) => match kill_process(pid.get(), Signal::TERM) {
            Err(error) if error != Errno::SRCH => return Err(Failure::unknown(error)),
            _ => {}
        },
    }
    let mut stopped = has_ended(home, daemon, deadline).await?;
    let mut forced = false;
    if !stopped && let How::Forced(limit) = how {
        kill_tree(pid).await?;
        forced = true;
        stopped = has_ended(home, daemon, Instant::now() + limit).await?;
    }
    if !stopped {
        let hint = match how {
            How::Forced(_) => "",
            _ => "; use --force to permit forced cleanup",
        };
        let message = format!(
            "Timed out waiting for supervisor PID {pid} in {} to exit{hint}.",
            home.display()
        );
        return Err(Failure::new("STOP_NOT_CONFIRMED", message));
    }
    daemon.forget(home);
    let grace = if forced { Duration::ZERO } else { GRACE };
    end_terminals(home, how, grace).await?;
    let asked = how == How::WithoutTerminals;
    let pid = Some(daemon.pid());
    Ok(outcome(home, "stopped", pid, forced, asked))
}

fn outcome(home: &Path, action: &str, pid: Option<i32>, forced: bool, asked: bool) -> Outcome {
    Outcome {
        data: Map::from_iter([
            ("action".into(), json!(action)),
            ("pid".into(), json!(pid)),
            ("forced".into(), json!(forced)),
            ("usedLifecycleRpc".into(), json!(asked)),
            ("home".into(), json!(home)),
        ]),
        id: action.into(),
        text: format!("{}: {}", action.replace('_', " "), home.display()),
    }
}

/// A signal would end the terminals too.
async fn ask(home: &Path, daemon: &Instance, limit: Duration) -> Result<(), Failure> {
    let deadline = Instant::now() + limit;
    if daemon.listen.is_none() {
        let message = format!(
            "PID {} for {} has no listen address, so it cannot be asked to keep its terminals.",
            daemon.pid(),
            home.display()
        );
        return Err(Failure::new("STOP_NO_GRACEFUL_CHANNEL", message));
    }
    let mut client = Client::connect(home, daemon, limit).await?;
    let asked = if client.says("/features/terminalsSurviveRestart") == true {
        let left = deadline.saturating_duration_since(Instant::now());
        client.shut_down(TerminalFate::Stay, left).await
    } else {
        Err(cannot_keep(home, &client))
    };
    client.close().await;
    asked
}

/// An older Paseo would end them without a word.
fn cannot_keep(home: &Path, client: &Client) -> Failure {
    let version = client.says("/version");
    let named = version.as_str().map(|version| format!(" (v{version})"));
    let message = format!(
        "The daemon at home {}{} closes terminals when it stops. Update it first, or run `paseo-daemon stop` to stop it and close them.",
        home.display(),
        named.unwrap_or_default()
    );
    let mut failure = Failure::new("TERMINALS_KEEP_UNSUPPORTED", message);
    failure.more.insert("version".into(), version.clone());
    failure
}

async fn has_ended(home: &Path, daemon: &Instance, deadline: Instant) -> Result<bool, Failure> {
    while daemon.is_running() {
        if Instance::last(home)?.is_some_and(|now| !now.is_same(daemon)) {
            let message = format!(
                "Supervisor changed for {}; stop of PID {} was not confirmed.",
                home.display(),
                daemon.pid()
            );
            return Err(Failure::new(REPLACED, message));
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        sleep(PAUSE).await;
    }
    Ok(true)
}

/// The daemon did it itself, unless it was killed.
async fn end_terminals(home: &Path, how: How, grace: Duration) -> Result<(), Failure> {
    if how != How::WithoutTerminals {
        reap(home, grace, None).await?;
    }
    Ok(())
}
