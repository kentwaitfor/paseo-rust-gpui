//! The process that owns the data folder. It starts the worker, which does the work, and starts it
//! again after a crash.

use std::io::Write;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context;
use rustix::process::{Pid, Signal, kill_process_group};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::signal::unix::{Signal as Incoming, SignalKind, signal};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until, timeout};

use crate::adapters::lock_file::{Endpoints, LockFile};
use crate::adapters::log_file::LogFile;
use crate::adapters::program::How;
use crate::adapters::{files, machine};
use crate::lifecycle::{Notice, TerminalFate};
use crate::terminal_worker::{GRACE as GRACE_OF_TERMINALS, reap};

/// The first argument of the worker.
pub const WORKER: &str = "worker";

const REFRESH: Duration = Duration::from_secs(30);
/// How long the worker may take to end after it was asked.
const GRACE: Duration = Duration::from_secs(10);

/// How the worker ended, and what follows from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Again,
    Exit(u8),
}

/// What the worker was asked to end for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    Restart(TerminalFate),
    Stop(TerminalFate),
}

impl Asked {
    fn terminals(self) -> TerminalFate {
        let (Self::Restart(terminals) | Self::Stop(terminals)) = self;
        terminals
    }
}

/// Runs until the daemon ends, with `options` for every worker, and returns the exit code.
pub async fn run(home: &Path, desktop: bool, options: &[String]) -> anyhow::Result<u8> {
    let mut signals = Signals {
        terminate: signal(SignalKind::terminate())?,
        interrupt: signal(SignalKind::interrupt())?,
    };
    files::private_folder(home)?;
    let name = machine::host_name().await;
    let lock = tokio::task::block_in_place(|| LockFile::acquire(home, &name, desktop))?;
    let log = Log::new(home);
    let program = std::env::current_exe().context("cannot find this program")?;
    loop {
        log.note("Spawning worker", json!({ "workerEntry": program }));
        let worker = match Worker::start(&program, options, &log) {
            Ok(worker) => worker,
            Err(error) => {
                end_terminals(home, &log, "supervisor_exit").await;
                return Err(error);
            }
        };
        let (next, terminals) = worker.watch(&lock, &log, &mut signals).await;
        // The next daemon must not find terminals that somebody wanted to end.
        if terminals == TerminalFate::End {
            let when = match next {
                Next::Again => "before_respawn",
                Next::Exit(_) => "supervisor_exit",
            };
            end_terminals(home, &log, when).await;
        }
        if let Next::Exit(code) = next {
            return Ok(code);
        }
    }
}

/// Ends what the worker could not end.
async fn end_terminals(home: &Path, log: &Log, when: &str) {
    log.note("Closing terminals", json!({ "when": when }));
    match reap(home, GRACE_OF_TERMINALS, None).await {
        Ok(()) => log.note("Terminal cleanup finished", json!({ "when": when })),
        Err(error) => log.say(&format!("Terminal cleanup not confirmed ({when}): {error}")),
    }
}

/// Writes why the start failed to both places where the user can look.
pub fn report_failure(home: Option<&Path>, error: &anyhow::Error) {
    let message = format!("{error:#}");
    let _ = writeln!(std::io::stderr(), "{message}");
    if let Some(home) = home {
        LogFile::new(home).write(&log_line("fatal", &message));
    }
}

struct Signals {
    terminate: Incoming,
    interrupt: Incoming,
}

impl Signals {
    /// The name of the next one.
    async fn any(&mut self) -> &'static str {
        tokio::select! {
            _ = self.terminate.recv() => "SIGTERM",
            _ = self.interrupt.recv() => "SIGINT",
        }
    }
}

struct Worker {
    child: Child,
    input: Option<ChildStdin>,
    notices: Option<Lines<BufReader<ChildStdout>>>,
    copying: JoinHandle<()>,
}

impl Worker {
    fn start(program: &Path, options: &[String], log: &Log) -> anyhow::Result<Self> {
        let mut child = Command::new(program)
            .arg0("Paseo Daemon")
            .arg(WORKER)
            .args(options)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // A Ctrl-C in the terminal then only reaches the supervisor, which stops the worker in
            // good order.
            .process_group(0)
            .spawn()
            .context("cannot start the worker")?;
        let errors = child.stderr.take();
        Ok(Self {
            input: child.stdin.take(),
            notices: child.stdout.take().map(|out| BufReader::new(out).lines()),
            copying: tokio::spawn(copy(errors, log.clone())),
            child,
        })
    }

    async fn watch(
        mut self,
        lock: &LockFile,
        log: &Log,
        signals: &mut Signals,
    ) -> (Next, TerminalFate) {
        let mut ready = false;
        let mut asked = None;
        let mut failed = false;
        let mut deadline = None;
        let mut why = String::new();
        let worker = self.child.id();
        let supervisor = std::process::id();
        let mut refresh = tokio::time::interval(REFRESH);
        let status = loop {
            let (ask, reason) = tokio::select! {
                // What the worker said last counts before its end.
                biased;
                notice = next_notice(&mut self.notices) => match notice {
                    Notice::Ready { listen, server_id, owner } => {
                        ready = true;
                        log.note("Worker ready", json!({ "listen": listen }));
                        let at = Endpoints { listen, server_id, owner };
                        match tokio::task::block_in_place(|| lock.publish(Some(&at))) {
                            Ok(()) => continue,
                            Err(error) => {
                                log.say(&format!("Cannot say where the daemon listens: {error}"));
                                failed = true;
                                (Asked::Stop(TerminalFate::End), "endpoint_publication_failed".into())
                            }
                        }
                    }
                    Notice::Restart { terminals, reason } => {
                        log.asked("Worker requested restart", &reason, terminals);
                        (Asked::Restart(terminals), reason)
                    }
                    Notice::Stop { terminals, reason } => {
                        log.asked("Worker requested shutdown", &reason, terminals);
                        (Asked::Stop(terminals), reason)
                    }
                },
                name = signals.any() => {
                    (Asked::Stop(TerminalFate::End), format!("supervisor_received_{name}"))
                }
                status = self.child.wait() => break status,
                _ = refresh.tick() => match tokio::task::block_in_place(|| lock.refresh()) {
                    Ok(()) => continue,
                    Err(error) => {
                        log.say(&format!("The data folder is no longer ours: {error}"));
                        // They belong to the daemon that has it now.
                        (Asked::Stop(TerminalFate::Stay), "pid_lock_ownership_lost".into())
                    }
                },
                () = until(deadline) => {
                    log.note(
                        "Worker did not exit after graceful shutdown request; forcing process tree kill",
                        json!({ "reason": why, "supervisorPid": supervisor, "workerPid": worker }),
                    );
                    deadline = None;
                    self.kill();
                    continue;
                }
            };
            match (asked, ask) {
                (Some(Asked::Stop(_)), _) | (Some(_), Asked::Restart(_)) => continue,
                (_, Asked::Restart(terminals)) => {
                    log.asked("Restart requested", &reason, terminals);
                    log.say(&format!("{reason}. Stopping worker for restart..."));
                }
                (_, Asked::Stop(terminals)) => {
                    log.asked("Supervisor shutdown requested", &reason, terminals);
                    log.say(&format!("{reason}. Stopping worker..."));
                }
            }
            let message = "Supervisor requesting graceful worker shutdown";
            log.note(
                message,
                json!({
                    "reason": reason,
                    "keepTerminals": ask.terminals() == TerminalFate::Stay,
                    "supervisorPid": supervisor,
                    "workerPid": worker,
                }),
            );
            if asked.is_none() {
                why = reason;
                self.ask_to_stop(ask.terminals()).await;
                deadline = Some(Instant::now() + GRACE);
            }
            asked = Some(ask);
        };
        // The last lines of the log are still on their way. A program that the worker left can
        // hold its output open for longer.
        let _ = timeout(Duration::from_secs(1), self.copying).await;
        if let Err(error) = tokio::task::block_in_place(|| lock.publish(None)) {
            log.say(&format!("Cannot say that the worker ended: {error}"));
            failed = true;
        }
        let status = status.ok();
        let shown = exit(status);
        log.note("Worker exited", json!({ "exit": shown }));
        let next = after(asked, ready, failed, status);
        log.say(&match (asked, next) {
            _ if failed || (!ready && asked.is_none()) => {
                format!("Worker exited before successful readiness ({shown}). Supervisor exiting.")
            }
            (Some(_), Next::Exit(_)) => {
                format!("Worker exited ({shown}). Supervisor shutting down.")
            }
            (None, Next::Exit(_)) => format!("Worker exited ({shown}). Supervisor exiting."),
            (Some(_), Next::Again) => format!("Worker exited ({shown}). Restarting worker..."),
            (None, Next::Again) => format!("Worker crashed ({shown}). Restarting worker..."),
        });
        let terminals = match (asked, next) {
            // After a crash the next worker takes them over.
            (None, Next::Again) => TerminalFate::Stay,
            (None, Next::Exit(_)) => TerminalFate::End,
            _ if failed => TerminalFate::End,
            (Some(asked), _) => asked.terminals(),
        };
        (next, terminals)
    }

    async fn ask_to_stop(&mut self, terminals: TerminalFate) {
        if let Some(input) = &mut self.input {
            // If the worker cannot be reached, it is stopped by force later.
            let _ = input
                .write_all(format!("{}\n", terminals.stop()).as_bytes())
                .await;
        }
    }

    /// Ends the worker and what it started in its group.
    fn kill(&self) {
        let pid = self.child.id().and_then(|pid| i32::try_from(pid).ok());
        if let Some(pid) = pid.and_then(Pid::from_raw) {
            // An error means that all of them are gone.
            let _ = kill_process_group(pid, Signal::KILL);
        }
    }
}

/// How the worker ended, in Paseo's words.
fn exit(status: Option<ExitStatus>) -> String {
    let how = status.map(How::from);
    match how {
        Some(How::Code(code)) => format!("code {code}"),
        Some(how) => how.signal_name().unwrap_or_else(|| "unknown".into()),
        None => "unknown".into(),
    }
}

fn after(asked: Option<Asked>, ready: bool, failed: bool, status: Option<ExitStatus>) -> Next {
    use std::os::unix::process::ExitStatusExt;

    let code = status.and_then(|status| status.code());
    let ended_by = status.and_then(|status| status.signal());
    match asked {
        _ if failed => Next::Exit(1),
        Some(Asked::Stop(_)) => Next::Exit(0),
        Some(Asked::Restart(_)) => Next::Again,
        // Trying again would fail in the same way.
        None if !ready => Next::Exit(1),
        None if code == Some(0) => Next::Exit(0),
        // Somebody ended the worker on purpose.
        None if ended_by == Some(Signal::TERM.as_raw()) => Next::Exit(1),
        None => Next::Again,
    }
}

/// Waits for ever once the worker says nothing more.
async fn next_notice(notices: &mut Option<Lines<BufReader<ChildStdout>>>) -> Notice {
    while let Some(lines) = notices {
        match lines.next_line().await {
            Ok(Some(line)) => {
                if let Ok(notice) = serde_json::from_str(&line) {
                    return notice;
                }
            }
            Ok(None) | Err(_) => *notices = None,
        }
    }
    std::future::pending().await
}

async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}

async fn copy(from: Option<ChildStderr>, log: Log) {
    let Some(mut from) = from else { return };
    let mut some = vec![0; 16 * 1024];
    while let Ok(length @ 1..) = from.read(&mut some).await {
        log.write(&some[..length]);
    }
}

/// Goes to `daemon.log` and to the terminal, if there is one.
#[derive(Clone)]
struct Log(Arc<Mutex<LogFile>>);

impl Log {
    fn new(home: &Path) -> Self {
        Self(Arc::new(Mutex::new(LogFile::new(home))))
    }

    fn say(&self, message: &str) {
        self.write(&log_line("info", message));
    }

    /// Says more, in fields of their own.
    fn note(&self, message: &str, more: Value) {
        let mut fields = log_fields("info", message);
        if let (Value::Object(fields), Value::Object(more)) = (&mut fields, more) {
            fields.extend(more);
        }
        self.write(format!("{fields}\n").as_bytes());
    }

    fn asked(&self, message: &str, reason: &str, terminals: TerminalFate) {
        let stay = terminals == TerminalFate::Stay;
        self.note(message, json!({ "reason": reason, "keepTerminals": stay }));
    }

    fn write(&self, lines: &[u8]) {
        // The program that started the daemon can close its end. The file still has everything.
        let _ = std::io::stderr().write_all(lines);
        let mut file = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        file.write(lines);
    }
}

fn log_line(level: &str, message: &str) -> Vec<u8> {
    format!("{}\n", log_fields(level, message)).into_bytes()
}

fn log_fields(level: &str, message: &str) -> Value {
    json!({
        "level": level,
        "time": format!("{:.3}", jiff::Timestamp::now()),
        "pid": std::process::id(),
        "name": "DaemonRunner",
        "msg": message,
    })
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;

    use super::*;

    #[test]
    fn an_end_is_told_in_words_of_paseo() {
        assert_eq!(exit(Some(ExitStatus::from_raw(3 << 8))), "code 3");
        assert_eq!(exit(Some(ExitStatus::from_raw(9))), "SIGKILL");
        assert_eq!(exit(None), "unknown");
    }

    #[test]
    fn only_a_crash_or_a_request_brings_a_new_worker() {
        let code = |code: i32| Some(ExitStatus::from_raw(code << 8));
        let killed = |signal: i32| Some(ExitStatus::from_raw(signal));
        let restart = Asked::Restart(TerminalFate::Stay);
        let stop = Asked::Stop(TerminalFate::End);
        let cases = [
            (None, true, false, code(3), Next::Again),
            (None, true, false, killed(9), Next::Again),
            (None, true, false, killed(15), Next::Exit(1)),
            (None, true, false, code(0), Next::Exit(0)),
            (None, false, false, code(1), Next::Exit(1)),
            (Some(restart), true, false, killed(9), Next::Again),
            (Some(stop), true, false, killed(9), Next::Exit(0)),
            (Some(stop), true, true, code(0), Next::Exit(1)),
        ];
        for (asked, ready, failed, status, next) in cases {
            assert_eq!(
                after(asked, ready, failed, status),
                next,
                "{asked:?} {status:?}"
            );
        }
    }
}
