//! The user's `opencode` program as a web server that only this machine can reach.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use rustix::process::{Pid, Signal, kill_process_group};
use tokio::io::AsyncReadExt;
use tokio::process::ChildStdout;
use tokio::sync::watch;

use super::super::child::ProcessGroup;
use super::super::program::{Launch, installed};
use super::http::Api;
use crate::providers::ProviderError;

const START_LIMIT: Duration = Duration::from_secs(30);
/// How long the server may take to end by itself.
const END_LIMIT: Duration = Duration::from_secs(5);
/// How much of what the server prints is searched for its address.
const PRINTED_LIMIT: usize = 8192;
/// OpenCode runs here, because it treats the folder that it starts in as a project.
const FOLDER: &str = "opencode-home";

/// A running server. Dropping it ends the server and everything it started.
pub struct Server {
    pub api: Api,
    group: Arc<ProcessGroup>,
    end: watch::Receiver<Option<String>>,
}

impl Server {
    /// `None` if OpenCode is not installed.
    pub async fn start(launch: &Launch, home: &Path) -> Result<Option<Self>, ProviderError> {
        let cannot = |error: std::io::Error| {
            ProviderError(format!("OpenCode v2 server cannot start: {error}"))
        };
        let folder = folder(home);
        let made = tokio::fs::create_dir_all(&folder).await;
        made.map_err(cannot)?;
        let password = BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let mut command = launch.command();
        command
            .args(["serve", "--hostname", "127.0.0.1", "--port", "0"])
            .env("OPENCODE_PASSWORD", &password)
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .process_group(0);
        let Some(mut child) = installed("OpenCode", command.spawn())? else {
            return Ok(None);
        };
        let id = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
        let (Some(id), Some(mut stdout)) = (id, child.stdout.take()) else {
            return Err(ProviderError("OpenCode v2 server ended at once".into()));
        };
        let group = Arc::new(ProcessGroup::new(id));
        let (ended, mut end) = watch::channel(None);
        tokio::spawn(async move {
            let code = child.wait().await.ok().and_then(|status| status.code());
            let code = code.map_or("null".into(), |code| code.to_string());
            ended.send_replace(Some(code));
        });
        // From here on, leaving early ends the program.
        let mut server = Self {
            api: Api::new(0, &password),
            group,
            end: end.clone(),
        };
        let port = tokio::select! {
            port = tokio::time::timeout(START_LIMIT, address(&mut stdout)) => port,
            code = end.wait_for(Option::is_some) => {
                let code = code.ok().and_then(|code| code.clone()).unwrap_or_default();
                let why = format!("OpenCode v2 server exited during startup ({code})");
                return Err(ProviderError(why));
            }
        };
        let port = port.map_err(|_| {
            let limit = START_LIMIT.as_secs();
            ProviderError(format!(
                "OpenCode v2 server startup timed out after {limit}s"
            ))
        })?;
        server.api = Api::new(port.map_err(cannot)?, &password);
        // The server would stop if nobody read what it prints.
        tokio::spawn(async move { tokio::io::copy(&mut stdout, &mut tokio::io::sink()).await });
        server
            .api
            .get::<serde_json::Value>("/api/info", &[])
            .await?;
        Ok(Some(server))
    }

    /// Ends when the server does, and says why. It does not keep the server.
    pub fn watch(&self) -> impl Future<Output = String> + Send + use<> {
        let mut end = self.end.clone();
        async move {
            let code = end.wait_for(Option::is_some).await;
            // The task that sends this only stops with the daemon.
            let code = code.ok().and_then(|code| code.clone());
            let code = code.unwrap_or_default();
            format!("OpenCode helper server exited ({code})")
        }
    }

    pub fn runs(&self) -> bool {
        self.end.borrow().is_none()
    }

    /// Asks the server to end, and waits for it.
    pub async fn close(self) {
        let group = Arc::clone(&self.group);
        let noted = tokio::task::spawn_blocking(move || group.note_descendants());
        if let Err(error) = noted.await {
            tracing::error!(%error, "the commands of OpenCode are not known");
        }
        if self.runs()
            && let Err(error) = kill_process_group(self.group.leader(), Signal::TERM)
        {
            tracing::debug!(%error, "OpenCode ended by itself");
        }
        self.group.wait_until_gone(END_LIMIT).await;
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.group.kill();
    }
}

/// The folder that stands for no project.
pub fn folder(home: &Path) -> std::path::PathBuf {
    home.join(FOLDER)
}

/// Waits until the server prints its port.
async fn address(stdout: &mut ChildStdout) -> std::io::Result<u16> {
    let mut printed = vec![];
    let mut piece = [0; 1024];
    loop {
        let count = stdout.read(&mut piece).await?;
        if count == 0 {
            // It is about to end, and that says more.
            return std::future::pending().await;
        }
        printed.extend_from_slice(&piece[..count]);
        if let Some(port) = port(&String::from_utf8_lossy(&printed)) {
            return Ok(port);
        }
        printed.drain(..printed.len().saturating_sub(PRINTED_LIMIT));
    }
}

fn port(printed: &str) -> Option<u16> {
    const BEFORE: &str = "server listening on http://127.0.0.1:";
    let mut places = printed.match_indices(BEFORE);
    places.find_map(|(at, _)| {
        let (port, _) = printed[at + BEFORE.len()..].split_once('\n')?;
        port.trim_end_matches('\r').parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn the_address_counts_when_its_line_is_complete() {
        let line = "opencode server listening on http://127.0.0.1:4096";
        assert_eq!(port(line), None);
        assert_eq!(port(&format!("hello\n{line}\r\n")), Some(4096));
        assert_eq!(port("server listening on http://127.0.0.1:x\n"), None);
    }

    #[tokio::test]
    async fn a_program_that_ends_or_is_missing_is_told() {
        let folder = TestFolder::new();
        let launch = |program: &[&str]| {
            let program = program.iter().map(|part| (*part).to_owned()).collect();
            Launch::new("opencode", Some(program), Default::default())
        };
        let missing = Server::start(&launch(&["/top/none"]), &folder.0).await;
        assert!(missing.unwrap().is_none());
        let script = ["/bin/sh", "-c", "exit 3"];
        let ended = Server::start(&launch(&script), &folder.0).await;
        let error = ended.err().unwrap().to_string();
        assert_eq!(error, "OpenCode v2 server exited during startup (3)");
    }
}
