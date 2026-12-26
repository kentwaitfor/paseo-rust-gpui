//! Asks a real shell.

use std::io::Read;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::System;
use crate::ask::{Answer, Attempt, End, Ran, Runner, Seeker};
use crate::printed::{FLAG, own};
use crate::shell::Printer;

/// The app's variables with those that the person's shell sets. It starts that shell with all of its
/// startup files, and waits for up to 30 seconds.
///
/// The shell starts this program again: see [`print_if_asked`](crate::print_if_asked).
pub fn of_shell() -> std::io::Result<Answer> {
    let printer = Printer {
        program: std::env::current_exe()?,
        arguments: vec![FLAG.into()],
    };
    let mark = Uuid::new_v4().simple().to_string();
    let (own, shell) = (own(), known_shell());
    let seeker = Seeker {
        system: if cfg!(target_os = "macos") {
            System::MacOs
        } else {
            System::Linux
        },
        own: &own,
        shell: shell.as_deref(),
        printer: &printer,
        mark: &mark[..12],
    };
    Ok(seeker.ask(&mut Shells::new()))
}

/// What Linux has as the shell of this user. macOS keeps it elsewhere, but always sets SHELL.
fn known_shell() -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let user = std::fs::metadata("/proc/self").ok()?.uid().to_string();
    let users = std::fs::read_to_string("/etc/passwd").ok()?;
    users.lines().find_map(|line| {
        let mut parts = line.split(':');
        let is_user = parts.nth(2)? == user;
        parts.nth(3).filter(|_| is_user).map(str::to_owned)
    })
}

pub(crate) struct Shells(Instant);

impl Shells {
    pub(crate) fn new() -> Self {
        Self(Instant::now())
    }
}

impl Runner for Shells {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }

    fn run(&mut self, attempt: &Attempt) -> Ran {
        let mut command = Command::new(&attempt.shell);
        if let Some(name) = &attempt.name {
            command.arg0(name);
        }
        let started = command
            .args(&attempt.arguments)
            .env_clear()
            .envs(&attempt.variables)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        match started {
            Ok(shell) => follow(shell, Instant::now() + attempt.time),
            Err(error) => Ran {
                end: End::NotStarted(error.to_string()),
                output: String::new(),
                errors: String::new(),
            },
        }
    }
}

/// It counts as running while some program that it started can still write.
fn follow(mut shell: Child, until: Instant) -> Ran {
    let output = read(shell.stdout.take());
    let errors = read(shell.stderr.take());
    let left = || until.saturating_duration_since(Instant::now());
    let output = output.recv_timeout(left());
    let errors = errors.recv_timeout(left());
    let mut end = None;
    if output.is_ok() && errors.is_ok() {
        end = shell.try_wait().transpose();
        while end.is_none() && !left().is_zero() {
            thread::sleep(Duration::from_millis(1).min(left()));
            end = shell.try_wait().transpose();
        }
    }
    let end = match end {
        Some(Ok(status)) if status.signal().is_some() => End::Signal,
        Some(Ok(status)) => End::Exit(status.code().unwrap_or_default()),
        Some(Err(error)) => End::NotStarted(error.to_string()),
        None => {
            // A shell for a person ignores the gentler signal that Paseo sends, and would go on.
            let _ = shell.kill();
            let _ = shell.wait();
            End::Late
        }
    };
    Ran {
        end,
        output: output.unwrap_or_default(),
        errors: errors.unwrap_or_default(),
    }
}

fn read(from: Option<impl Read + Send + 'static>) -> Receiver<String> {
    let (tell, told) = channel();
    thread::spawn(move || {
        let mut all = Vec::new();
        if let Some(mut from) = from {
            // What came before an error counts.
            let _ = from.read_to_end(&mut all);
        }
        let _ = tell.send(String::from_utf8_lossy(&all).into_owned());
    });
    told
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use super::*;
    use crate::ask::{Failure, Reason};
    use crate::{Variables, printed};

    const MARK: &str = "0123456789ab";

    /// Asks a stand-in for a shell, with a home folder of its own.
    fn ask(name: &str, script: &str, time: &str) -> (Answer, String) {
        // One at a time. A shell that starts in one test can hold a script open that another just wrote.
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _turn = TURN.lock();
        let folder = format!("paseo-shell-{}-{name}", std::process::id());
        let folder: PathBuf = std::env::temp_dir().join(folder);
        fs::create_dir_all(&folder).unwrap();
        let shell = folder.join("stand-in");
        fs::write(&shell, format!("#!/bin/sh\n{script}")).unwrap();
        fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();
        let home = folder.to_str().unwrap().to_owned();
        let own = [
            ("HOME", &*home),
            ("SHELL", shell.to_str().unwrap()),
            ("PATH", "/usr/bin:/bin"),
            ("PASEO_SHELL_ENV_TIMEOUT_MS", time),
            ("PASEO_SUPERVISED", "1"),
        ];
        let own: Variables = own.map(|(name, value)| (name.into(), value.into())).into();
        // This test program prints them, among what it says about its tests.
        let arguments = ["--nocapture", "--exact", "device::tests::prints"];
        let printer = Printer {
            program: std::env::current_exe().unwrap(),
            arguments: arguments.map(str::to_owned).into(),
        };
        let seeker = Seeker {
            system: System::Linux,
            own: &own,
            shell: None,
            printer: &printer,
            mark: MARK,
        };
        let answer = seeker.ask(&mut Shells::new());
        fs::remove_dir_all(folder).unwrap();
        (answer, home)
    }

    #[test]
    fn prints() {
        if std::env::args()
            .next_back()
            .is_some_and(|last| last == MARK)
        {
            println!("{}", printed::marked(&own(), MARK));
        }
    }

    #[test]
    fn the_shell_adds_what_it_sets() {
        let script = "echo Welcome\nexport PATH=\"$HOME/tools:$PATH\" SAID='a \"b\"\n{ü}' FLAGS=\"$1$2$3\" SEEN=\"$PASEO_SUPERVISED.\"\neval \"$4\"";
        let (answer, home) = ask("adds", script, "20000");
        assert!(answer.is_from_shell, "{answer:?}");
        assert_eq!(answer.failures, []);
        let value = |name| answer.variables[name].as_str();
        assert_eq!(value("PATH"), format!("{home}/tools:/usr/bin:/bin"));
        assert_eq!(value("SAID"), "a \"b\"\n{ü}");
        assert_eq!(value("FLAGS"), "-i-l-c");
        // The shell does not see what is only for the app, and the app keeps it.
        assert_eq!(value("SEEN"), ".");
        assert_eq!(value("PASEO_SUPERVISED"), "1");
    }

    #[test]
    fn a_shell_that_hangs_is_asked_in_another_way() {
        // It ignores the gentle signal, as a real one does.
        let script = "[ \"$1\" = -i ] && { trap '' TERM; echo stuck >&2; while :; do /bin/sleep 0.1; done; }\neval \"$3\"";
        let start = Instant::now();
        let (answer, _) = ask("hangs", script, "4000");
        assert!(answer.is_from_shell, "{answer:?}");
        assert_eq!(answer.failures.len(), 1);
        assert_eq!(answer.failures[0].reason, Reason::Late);
        assert!(start.elapsed() >= Duration::from_secs(2));
    }

    #[test]
    fn without_an_answer_the_app_keeps_its_own() {
        let (answer, _) = ask("fails", "echo no >&2\nexit 42", "20000");
        assert!(!answer.is_from_shell);
        assert_eq!(answer.variables["PATH"], "/usr/bin:/bin");
        let failure = Failure {
            reason: Reason::Exit(42),
            errors: "no\n".into(),
        };
        assert_eq!(answer.failures, [failure.clone(), failure]);
    }

    #[test]
    fn a_shell_can_be_missing() {
        let attempt = Attempt {
            shell: "/nowhere/sh".into(),
            name: None,
            arguments: vec![],
            variables: Variables::new(),
            time: Duration::from_secs(20),
        };
        let ran = Shells::new().run(&attempt);
        assert!(matches!(ran.end, End::NotStarted(_)), "{ran:?}");
    }
}
