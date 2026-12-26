//! Restarts and updates a daemon, as Paseo's settings do. The daemon answers before it stops. It
//! is done once another process of it answers.

use std::time::Duration;

use gpui::{App, AsyncApp, Task};
use paseo_client::questions::Failure;
use paseo_network::{Client, News};
use paseo_protocol::{
    DaemonGetStatusRequest, DaemonGetStatusResponsePayload,
    DaemonUpdateProgressMessagePayloadPhase as WirePhase, DaemonUpdateRequestMessage,
    RestartServerRequestMessage, SessionOutboundMessage,
};
use paseo_settings::host::Phase;
use paseo_settings_view::Tell;

use crate::daemon::why;

const BETWEEN_LOOKS: Duration = Duration::from_millis(250);
const PATIENCE: Duration = Duration::from_mins(10);

/// The process that answers for a daemon.
#[derive(Debug, Clone, PartialEq)]
struct Worker {
    pid: f64,
    server_id: String,
    version: Option<String>,
    /// What may still run of the terminals that it was to close.
    left: Vec<String>,
}

impl From<&DaemonGetStatusResponsePayload> for Worker {
    fn from(told: &DaemonGetStatusResponsePayload) -> Self {
        let left = told.terminal_cleanup_unconfirmed.iter().flatten();
        let left = left.map(|left| {
            let (pid, role) = (left.pid.0, &left.role);
            format!("pid {pid} ({role}): {} ({})", left.reason, left.detail)
        });
        Self {
            pid: told.pid.0,
            server_id: told.server_id.clone(),
            version: told.version.clone().flatten(),
            left: left.collect(),
        }
    }
}

/// Whether the connection is only gone for now.
const fn may_come_back(failure: &Failure) -> bool {
    matches!(failure, Failure::Lost { .. } | Failure::TimedOut(_))
}

async fn worker(client: &Client) -> Result<Worker, Failure> {
    let asked = DaemonGetStatusRequest {
        r#type: Default::default(),
        request_id: String::new(),
        include_providers: None,
        force_refresh: None,
    };
    let answer = client.ask(asked).await?;
    Ok(Worker::from(&answer.payload))
}

/// Waits for another process than `before`.
async fn next_worker(client: &Client, before: &Worker, cx: &AsyncApp) -> Result<Worker, String> {
    let looks = PATIENCE.as_millis() / BETWEEN_LOOKS.as_millis();
    for _ in 0..looks {
        match worker(client).await {
            Ok(now) if now.server_id != before.server_id => {
                return Err("Daemon identity changed".into());
            }
            Ok(now) if now.pid.to_bits() != before.pid.to_bits() => return Ok(now),
            Ok(_) => {}
            Err(failure) if may_come_back(&failure) => {}
            Err(failure) => return Err(why(failure)),
        }
        cx.background_executor().timer(BETWEEN_LOOKS).await;
    }
    Err("Replacement worker could not be confirmed. Check daemon status and logs.".into())
}

pub(crate) fn restart(
    client: Client,
    closes_terminals: bool,
    cx: &App,
) -> Task<Result<(), String>> {
    cx.spawn(async move |cx| {
        let before = worker(&client).await.map_err(why)?;
        let asked = RestartServerRequestMessage {
            r#type: Default::default(),
            reason: Some(format!("settings_daemon_restart_{}", before.server_id)),
            request_id: String::new(),
            kill_terminals: closes_terminals.then_some(true),
        };
        let was_heard = match client.ask(asked).await {
            Ok(_) => true,
            Err(failure) if may_come_back(&failure) => false,
            Err(failure) => return Err(why(failure)),
        };
        let now = next_worker(&client, &before, cx).await;
        let now = now.map_err(|why| format!("Restart acknowledged: {was_heard}. Error: {why}"))?;
        if closes_terminals && !now.left.is_empty() {
            return Err(left_running(&now.left));
        }
        Ok(())
    })
}

fn left_running(left: &[String]) -> String {
    format!(
        "The daemon restarted, but closing its terminals was not confirmed; these processes may \
        still be running:\n{}\nStopping the daemon retries the cleanup.",
        left.join("\n")
    )
}

pub(crate) fn update(client: Client, tell: Tell, cx: &App) -> Task<Result<String, String>> {
    let mut news = client.follow();
    let follow = cx.spawn(async move |cx| {
        while let Some(news) = news.recv().await {
            let News::Message(message) = news else {
                continue;
            };
            if let SessionOutboundMessage::DaemonUpdateProgress(told) = &*message {
                let phase = match told.payload.phase {
                    WirePhase::Starting => Phase::Starting,
                    WirePhase::Downloading => Phase::Downloading,
                    WirePhase::Installing => Phase::Installing,
                    WirePhase::Complete => Phase::Complete,
                };
                cx.update(|cx| tell(phase, cx));
            }
        }
    });
    cx.spawn(async move |cx| {
        // It ends with this.
        let _follow = follow;
        let before = worker(&client).await.map_err(why)?;
        let asked = DaemonUpdateRequestMessage {
            r#type: Default::default(),
            request_id: String::new(),
        };
        let answer = client.ask(asked).await.map_err(why)?;
        let told = &answer.payload;
        if !told.success {
            let why = told.error.clone();
            return Err(why.unwrap_or_else(|| "Package installation failed".into()));
        }
        let now = next_worker(&client, &before, cx).await;
        let now = now.and_then(|now| match (&now.version, &told.new_version) {
            (Some(now), Some(installed)) if now == installed => Ok(now.clone()),
            (now, installed) => Err(format!(
                "Expected installed version {}; observed worker {}.",
                installed.as_deref().unwrap_or("unknown"),
                now.as_deref().unwrap_or("null"),
            )),
        });
        now.map_err(|why| {
            format!("Package installed; replacement worker version was not confirmed. Error: {why}")
        })
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_may_still_run_is_named() {
        let told = json!({
            "requestId": "a", "serverId": "srv", "version": "0.22.4", "pid": 7, "nodePath": "",
            "listen": null, "providers": [], "terminalCleanupUnconfirmed": [
                { "pid": 12, "role": "shell", "reason": "alive", "detail": "did not end" },
            ],
        });
        let told: DaemonGetStatusResponsePayload = serde_json::from_value(told).expect("a status");
        let worker = Worker::from(&told);
        assert_eq!(
            (worker.pid, worker.version.as_deref()),
            (7., Some("0.22.4"))
        );
        let text = left_running(&worker.left);
        assert!(
            text.contains("\npid 12 (shell): alive (did not end)\n"),
            "{text}"
        );
    }
}
