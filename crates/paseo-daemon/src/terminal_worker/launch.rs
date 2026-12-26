//! Starts a worker that does not belong to the daemon. The daemon starts a launcher, which starts
//! the worker and ends, so the system adopts the worker. Who ends the daemon with everything that it
//! started then does not find the worker.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use paseo_terminals::Starter;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use super::record::{MARKER, ProcessId, Record, RecordId, folder, path_of, read};
use super::runtime;
use super::serve::{Setup, serve};
use crate::STARTER;
use crate::adapters::files;
use crate::adapters::log_lines::LogLines;
use crate::adapters::starting::{Start, output_of};
use crate::config::LogFormat;

/// The first option when this program becomes the launcher.
pub const LAUNCHER: &str = "terminal-worker-launcher";

const LIMIT: Duration = Duration::from_secs(20);
/// How long the launcher waits for the worker.
const LIMIT_OF_WORKER: Duration = Duration::from_secs(15);

/// How a new worker comes to be. Tests have a worker without a process of its own.
pub type Launch = Box<dyn Fn() -> BoxFuture<'static, Result<Record, LaunchError>> + Send + Sync>;

#[derive(Debug, thiserror::Error)]
#[error("Terminal worker failed to start: {0}")]
pub struct LaunchError(String);

impl From<io::Error> for LaunchError {
    fn from(error: io::Error) -> Self {
        Self(error.to_string())
    }
}

/// Launches workers from this program.
pub fn launch(home: PathBuf) -> Launch {
    Box::new(move || Box::pin(start(home.clone())))
}

async fn start(home: PathBuf) -> Result<Record, LaunchError> {
    let place = home.clone();
    let (program, runtime) = tokio::task::spawn_blocking(move || {
        files::private_folder(&folder(&place))?;
        let program = std::env::current_exe()?;
        // While the program is worked on, there would be a new copy all the time.
        if cfg!(debug_assertions) && std::env::var_os("PASEO_COPY_TERMINAL_WORKER").is_none() {
            return io::Result::Ok((program, None));
        }
        let copied = runtime::copy(&place, &program)?;
        Ok((copied.program, Some(copied.runtime)))
    })
    .await
    .map_err(io::Error::from)??;
    let record = RecordId::new();
    let mut launcher = tokio::process::Command::new(program);
    launcher
        .arg(LAUNCHER)
        .args([record.as_str()])
        .arg(&home)
        .args(runtime)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(LIMIT, output_of(&mut launcher))
        .await
        .map_err(|_| LaunchError("it did not start in time".into()))??;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(LaunchError(error.trim().to_owned()));
    }
    let said = String::from_utf8_lossy(&output.stdout);
    let pid = said.trim().parse::<i32>().ok();
    let pid: Option<ProcessId> = pid.and_then(|pid| pid.try_into().ok());
    let pid = pid.ok_or_else(|| LaunchError(format!("its launcher said {said:?}")))?;
    let found = read(&path_of(&home, pid))?;
    if found.record_id != record {
        return Err(LaunchError("its record belongs to another worker".into()));
    }
    Ok(found)
}

/// What both the launcher and the worker get: the name of the record, the data folder and maybe the
/// copy that they run from.
struct Arguments {
    record: RecordId,
    home: PathBuf,
    runtime: Option<String>,
}

impl Arguments {
    fn read(mut arguments: impl Iterator<Item = OsString>) -> Option<Self> {
        let record = arguments.next()?.into_string().ok()?;
        Some(Self {
            record: record.try_into().ok()?,
            home: arguments.next()?.into(),
            runtime: arguments.next().and_then(|name| name.into_string().ok()),
        })
    }
}

/// Starts a worker and prints its process number.
pub fn run_launcher(arguments: impl Iterator<Item = OsString>) -> ExitCode {
    let launched = Arguments::read(arguments)
        .ok_or_else(|| "wrong arguments".to_owned())
        .and_then(|arguments| start_worker(&arguments));
    match launched {
        Ok(pid) => {
            println!("{pid}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn start_worker(arguments: &Arguments) -> Result<u32, String> {
    let text = |error: io::Error| error.to_string();
    let log = log_path(&arguments.home);
    files::private_file(&log).map_err(text)?;
    let log = OpenOptions::new().append(true).open(log).map_err(text)?;
    let mut worker = Command::new(std::env::current_exe().map_err(text)?)
        .args([MARKER, arguments.record.as_str()])
        .arg(&arguments.home)
        .args(&arguments.runtime)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(log)
        .start()
        .map_err(text)?;
    let (sender, said) = mpsc::channel();
    if let Some(output) = worker.stdout.take() {
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(output).read_line(&mut line);
            let _ = sender.send(line);
        });
    }
    let said = said.recv_timeout(LIMIT_OF_WORKER);
    if said.as_deref().is_ok_and(|line| line.trim_end() == READY) {
        return Ok(worker.id());
    }
    // It must not stay without anybody who knows it.
    let _ = worker.kill();
    let _ = worker.wait();
    Err(match said {
        Err(_) => format!("Terminal worker did not report ready within {LIMIT_OF_WORKER:?}"),
        Ok(line) if line.is_empty() => "Terminal worker exited before it was ready".into(),
        Ok(line) => line.trim_end().to_owned(),
    })
}

/// What the worker says to the launcher once it listens. Everything else is an error.
const READY: &str = "ready";

fn log_path(home: &Path) -> PathBuf {
    home.join("terminal-worker.log")
}

/// Runs a worker.
#[tokio::main]
pub async fn run_worker(arguments: impl Iterator<Item = OsString>) -> ExitCode {
    tracing_subscriber::registry()
        .with(LevelFilter::INFO)
        .with(LogLines::new(LogFormat::Json))
        .init();
    let served = async {
        // Whoever ends the daemon's group must not end this.
        rustix::process::setsid()?;
        let wrong = || io::Error::other("wrong arguments");
        let arguments = Arguments::read(arguments).ok_or_else(wrong)?;
        let setup = Setup {
            home: arguments.home,
            record: arguments.record,
            runtime: arguments.runtime,
            starter: Starter {
                program: std::env::current_exe()?,
                arguments: vec![STARTER.into()],
            },
        };
        serve(setup, |socket| {
            tracing::info!(socket = %socket.display(), "ready");
            say(READY);
        })
        .await
    };
    let served = served.await;
    let code = match served {
        Ok(()) => 0,
        Err(error) => {
            tracing::error!(%error, "the terminal worker cannot go on");
            say(&error.to_string().replace('\n', " | "));
            1
        }
    };
    // Threads that wait for something must not hold up the end.
    std::process::exit(code)
}

/// Says one thing to the launcher, which does not listen any longer.
fn say(line: &str) {
    let mut output = io::stdout();
    let _ = writeln!(output, "{line}");
    let _ = output.flush();
    if let Ok(nothing) = OpenOptions::new().write(true).open("/dev/null") {
        let _ = rustix::stdio::dup2_stdout(nothing);
    }
}
