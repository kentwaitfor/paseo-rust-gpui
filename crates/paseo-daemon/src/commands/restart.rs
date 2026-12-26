//! Gets a daemon a new worker and says so only once that is ready.

use std::path::Path;
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::time::{Instant, sleep};

use super::client::{Client, LOST, NOT_READY, NOT_RUNNING, REPLACED, TOO_LATE, UNREACHABLE};
use super::failure::Failure;
use super::{Outcome, PAUSE};
use crate::adapters::lock_file::Instance;
use crate::lifecycle::TerminalFate;
use crate::terminal_worker::retry;

/// For one try to reach the new worker.
const TRY: Duration = Duration::from_secs(1);

pub async fn restart(
    home: &Path,
    limit: Duration,
    terminals: TerminalFate,
) -> Result<Outcome, Failure> {
    let deadline = Instant::now() + limit;
    let left = || {
        let left = deadline.saturating_duration_since(Instant::now());
        left.max(Duration::from_millis(1))
    };
    let Some(daemon) = Instance::running(home)? else {
        let message = format!("Daemon is not running for {}.", home.display());
        return Err(Failure::new(NOT_RUNNING, message));
    };
    let mut client = Client::connect(home, &daemon, left()).await?;
    let server = client.says("/serverId").clone();
    let asked = async {
        let worker = client.status(left()).await?["pid"].clone();
        check_supervisor(home, &daemon)?;
        let heard = match client.restart(terminals, left()).await {
            Ok(()) => true,
            // The worker can end before its answer arrives.
            Err(failure) if comes_back(&failure) => false,
            Err(failure) => return Err(failure),
        };
        Ok((worker, heard))
    };
    let asked = asked.await;
    client.close().await;
    let (worker, heard) = asked?;
    let mut last = "No replacement worker observed".to_owned();
    while Instant::now() < deadline {
        match replacement(home, &daemon, &server, left()).await {
            Ok(new) if new != worker => {
                check_supervisor(home, &daemon)?;
                if !terminals.stay() {
                    retry(home).await?;
                }
                return Ok(outcome(home, &daemon, &worker, &new, heard));
            }
            Ok(_) => {}
            Err(failure) => {
                last = failure.message.clone();
                if [REPLACED, NOT_RUNNING].contains(&&*failure.code) {
                    break;
                }
                if !comes_back(&failure) {
                    return Err(failure);
                }
            }
        }
        sleep(PAUSE.min(left())).await;
    }
    let home = home.display();
    let message = format!(
        "Replacement was not confirmed for home {home}. Restart acknowledged: {heard}. Last observation: {last}"
    );
    Err(Failure::new("RESTART_NOT_CONFIRMED", message))
}

fn check_supervisor(home: &Path, daemon: &Instance) -> Result<(), Failure> {
    if Instance::running(home)?.is_some_and(|now| now.is_same(daemon)) {
        return Ok(());
    }
    let home = home.display();
    let message = format!("Supervisor exited or was replaced for {home}.");
    Err(Failure::new(REPLACED, message))
}

/// Whether it is worth another try.
fn comes_back(failure: &Failure) -> bool {
    [LOST, TOO_LATE, UNREACHABLE, NOT_READY].contains(&&*failure.code)
}

/// The process number of the worker that answers now.
async fn replacement(
    home: &Path,
    daemon: &Instance,
    server: &Value,
    left: Duration,
) -> Result<Value, Failure> {
    let deadline = Instant::now() + left;
    let mut client = Client::connect(home, daemon, TRY.min(left)).await?;
    let status = if client.says("/serverId") == server {
        // It asks every provider, which can take seconds.
        let left = deadline.saturating_duration_since(Instant::now());
        client.status(left).await
    } else {
        Err(Failure::unknown("Connected peer identity changed"))
    };
    client.close().await;
    Ok(status?["pid"].clone())
}

fn outcome(home: &Path, daemon: &Instance, old: &Value, new: &Value, heard: bool) -> Outcome {
    let target = format!("home {}", home.display());
    Outcome {
        text: format!("Restarted worker {old} → {new} at {target}. Supervisor launch retained."),
        id: "restarted".into(),
        data: Map::from_iter([
            ("action".into(), json!("restarted")),
            ("target".into(), json!(target)),
            ("supervisorPid".into(), json!(daemon.pid())),
            ("previousWorkerPid".into(), old.clone()),
            ("workerPid".into(), new.clone()),
            ("acknowledged".into(), json!(heard)),
        ]),
    }
}
