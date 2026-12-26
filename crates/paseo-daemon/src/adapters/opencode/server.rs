//! OpenCode's web server: the user's `opencode` program, which only this machine can reach, or one
//! that somebody else runs.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use futures_util::future::BoxFuture;
use rustix::process::{Signal, kill_process_group};
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::ChildStdout;
use tokio::sync::watch;

use super::super::child::ProcessGroup;
use super::super::leftovers::{Noted, Started};
use super::super::program::{Launch, installed};
use super::bridge::Bridge;
use super::http::Api;
use super::link::{Link, reads_from};
use super::plugin;
use super::service::{BRIDGE_ADDRESS, Place, Surroundings, is_compatible};
use crate::adapters::starting::Start;
use crate::providers::ProviderError;
use crate::terminal_worker::processes::ProcessId;

const START_LIMIT: Duration = Duration::from_secs(30);
/// How long the server may take to end by itself.
const END_LIMIT: Duration = Duration::from_secs(5);
/// How much of what the server prints is searched for its address.
const PRINTED_LIMIT: usize = 8192;
/// OpenCode runs here, because it treats the folder that it starts in as a project.
const FOLDER: &str = "opencode-home";

/// A running server.
pub struct Server {
    pub api: Api,
    pub link: Arc<Link>,
    life: Life,
}

enum Life {
    Own(Process),
    /// Somebody else's. It ends for us when nobody listens at its address any more.
    Joined {
        address: String,
        refused: watch::Receiver<bool>,
    },
}

/// Our own server. Dropping it ends the server and everything it started.
struct Process {
    group: Arc<ProcessGroup>,
    /// For the next daemon, if this one crashes.
    _noted: Option<Noted>,
    end: watch::Receiver<Option<String>>,
}

impl Drop for Process {
    fn drop(&mut self) {
        self.group.kill();
    }
}

/// Does what needs to wait for files.
async fn with_files<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ProviderError> + Send + 'static,
) -> Result<T, ProviderError> {
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_else(|error| Err(ProviderError(error.to_string())))
}

fn unpacked(home: &Path) -> Result<PathBuf, ProviderError> {
    plugin::unpack(home)
        .map_err(|error| ProviderError(format!("OpenCode's plugin cannot be written: {error}")))
}

impl Server {
    /// Starts a server. `None` if OpenCode is not installed.
    pub async fn start(
        launch: &Launch,
        home: &Path,
        around: &Surroundings,
    ) -> Result<Option<Self>, ProviderError> {
        let cannot = |error: std::io::Error| {
            ProviderError(format!("OpenCode v2 server cannot start: {error}"))
        };
        let folder = folder(home);
        let made = tokio::fs::create_dir_all(&folder).await;
        made.map_err(cannot)?;
        let own = (home.to_owned(), around.clone());
        let settings = with_files(move || {
            let (home, around) = own;
            let plugin = unpacked(&home)?;
            let content = around.get(plugin::CONTENT);
            let settings = plugin::settings_folder(|name| around.get(name));
            if plugin::is_installed(&settings) {
                // OpenCode finds it there, and would load it twice otherwise.
                plugin::install(&settings)?;
                return Ok(content);
            }
            plugin::with_plugin(content.as_deref(), &plugin).map(Some)
        });
        let settings = settings.await?;
        let bridge = Bridge::start(around.bridge_port()?).await?;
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
        if let Some(settings) = settings {
            command.env(plugin::CONTENT, settings);
        }
        let started = Started::by(&command);
        let Some(mut child) = installed("OpenCode", command.start())? else {
            return Ok(None);
        };
        let id = child.id().and_then(|id| id.cast_signed().try_into().ok());
        let (Some(id), Some(mut stdout)): (Option<ProcessId>, _) = (id, child.stdout.take()) else {
            return Err(ProviderError("OpenCode v2 server ended at once".into()));
        };
        let group = Arc::new(ProcessGroup::new(id.get()));
        let (ended, mut end) = watch::channel(None);
        tokio::spawn(async move {
            let code = child.wait().await.ok().and_then(|status| status.code());
            let code = code.map_or("null".into(), |code| code.to_string());
            ended.send_replace(Some(code));
        });
        // From here on, leaving early ends the program.
        let mut process = Process {
            group,
            _noted: None,
            end: end.clone(),
        };
        process._noted = started.note(home, super::ID, id).await;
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
        let api = Api::new(port.map_err(cannot)?, &password);
        // The server would stop if nobody read what it prints.
        tokio::spawn(async move { tokio::io::copy(&mut stdout, &mut tokio::io::sink()).await });
        api.get::<Value>("/api/info", &[]).await?;
        let link = Link {
            api: api.clone(),
            bridge,
            advertised: None,
            plugin: None,
        };
        Ok(Some(Self {
            api,
            link: Arc::new(link),
            life: Life::Own(process),
        }))
    }

    /// Uses a server of somebody else. If it was only found, not named by the user, Paseo's plugin
    /// is put among the user's settings for it.
    pub async fn join(
        place: &Place,
        is_named: bool,
        home: &Path,
        around: &Surroundings,
    ) -> Result<Self, ProviderError> {
        let address = place.shown().to_owned();
        let mut api = place.api()?;
        let (sender, refused) = watch::channel(false);
        api.report_refusal(sender);
        let info = tokio::time::timeout(START_LIMIT, api.get::<Value>("/api/info", &[])).await;
        let unreachable = |why: String| {
            ProviderError(format!(
                "Cannot reach OpenCode v2 server at {address}: {why}"
            ))
        };
        let info = info
            .map_err(|_| unreachable("it did not answer in time".into()))?
            .map_err(|error| unreachable(error.to_string()))?;
        let version = info["version"].as_str().unwrap_or_default();
        if !is_compatible(version) {
            return Err(ProviderError(format!(
                "Unsupported OpenCode version {version}; version 2.0.10 or newer is required"
            )));
        }
        let own = home.to_owned();
        let plugin = with_files(move || unpacked(&own)).await?;
        if !is_named {
            prepare(&api, home, around).await?;
        }
        let advertised = around.bridge_address()?;
        if is_named && advertised.is_none() && !place.is_local() {
            return Err(ProviderError(format!(
                "Remote OpenCode requires {BRIDGE_ADDRESS} pointing to a reachable Paseo bridge \
                 tunnel and the Paseo plugin installed on the server"
            )));
        }
        let link = Link {
            api: api.clone(),
            bridge: Bridge::start(around.bridge_port()?).await?,
            advertised,
            plugin: Some(plugin),
        };
        Ok(Self {
            api,
            link: Arc::new(link),
            life: Life::Joined { address, refused },
        })
    }

    pub fn is_joined(&self) -> bool {
        matches!(self.life, Life::Joined { .. })
    }

    /// Ends when the server does, and says why. It does not keep the server.
    pub fn watch(&self) -> BoxFuture<'static, String> {
        match &self.life {
            Life::Own(process) => {
                let mut end = process.end.clone();
                Box::pin(async move {
                    let code = end.wait_for(Option::is_some).await;
                    // The task that sends this only stops with the daemon.
                    let code = code.ok().and_then(|code| code.clone());
                    let code = code.unwrap_or_default();
                    format!("OpenCode helper server exited ({code})")
                })
            }
            Life::Joined { address, refused } => {
                let (address, mut refused) = (address.clone(), refused.clone());
                Box::pin(async move {
                    if refused.wait_for(|refused| *refused).await.is_err() {
                        // Nobody uses the server any more, so nobody finds out.
                        return std::future::pending().await;
                    }
                    format!("OpenCode server at {address} stopped accepting connections")
                })
            }
        }
    }

    pub fn runs(&self) -> bool {
        match &self.life {
            Life::Own(process) => !process.group.leader_has_ended(),
            Life::Joined { refused, .. } => !*refused.borrow(),
        }
    }

    /// Asks our own server to end, and waits for it. Any other one goes on.
    pub async fn close(self) {
        let runs = self.runs();
        let Life::Own(process) = self.life else {
            return;
        };
        let group = Arc::clone(&process.group);
        let noted = tokio::task::spawn_blocking(move || group.note_descendants());
        if let Err(error) = noted.await {
            tracing::error!(%error, "the commands of OpenCode are not known");
        }
        if runs && let Err(error) = kill_process_group(process.group.leader(), Signal::TERM) {
            tracing::debug!(%error, "OpenCode ended by itself");
        }
        process.group.wait_until_gone(END_LIMIT).await;
    }
}

/// Puts the plugin where a running server finds it.
async fn prepare(api: &Api, home: &Path, around: &Surroundings) -> Result<(), ProviderError> {
    let folder = folder(home);
    let made = tokio::fs::create_dir_all(&folder).await;
    made.map_err(|error| ProviderError(format!("OpenCode's folder cannot be made: {error}")))?;
    let settings = plugin::settings_folder(|name| around.get(name));
    if !reads_from(api, &folder.to_string_lossy(), &settings).await? {
        return Err(ProviderError(format!(
            "OpenCode service does not use the expected configuration directory {}; configure the \
             bridge on that service explicitly",
            settings.display()
        )));
    }
    with_files(move || plugin::install(&settings)).await
}

/// The folder that stands for no project.
pub fn folder(home: &Path) -> PathBuf {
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
        let around = Surroundings {
            settings: Default::default(),
            inherited: |_| None,
        };
        let missing = Server::start(&launch(&["/top/none"]), &folder.0, &around).await;
        assert!(missing.unwrap().is_none());
        let script = ["/bin/sh", "-c", "exit 3"];
        let ended = Server::start(&launch(&script), &folder.0, &around).await;
        let error = ended.err().unwrap().to_string();
        assert_eq!(error, "OpenCode v2 server exited during startup (3)");
        // The record is there while the program runs, and goes with it.
        let records = folder.0.join("runtime/managed-processes");
        let look = format!(
            "while [ -z \"$(ls {})\" ]; do sleep 0.01; done; exit 4",
            records.display()
        );
        let ended = Server::start(&launch(&["/bin/sh", "-c", &look]), &folder.0, &around).await;
        let error = ended.err().unwrap().to_string();
        assert_eq!(error, "OpenCode v2 server exited during startup (4)");
        assert_eq!(std::fs::read_dir(records).unwrap().count(), 0);
    }
}
