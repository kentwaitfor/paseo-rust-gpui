//! Which shell to ask, how often and for how long.

use std::time::Duration;

use crate::shell::{Printer, attempts};
use crate::{System, Variables, for_others, printed};

const TIME: Duration = Duration::from_secs(30);

/// One start of the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub shell: String,
    /// What the shell gets as its own name, if not its path.
    pub name: Option<String>,
    pub arguments: Vec<String>,
    /// All of its variables.
    pub variables: Variables,
    pub time: Duration,
}

/// How a shell ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Exit(i32),
    Signal,
    /// It took too long, and was stopped.
    Late,
    NotStarted(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub end: End,
    pub output: String,
    pub errors: String,
}

/// Runs shells.
pub trait Runner {
    /// The time since some moment.
    fn now(&self) -> Duration;

    fn run(&mut self, attempt: &Attempt) -> Ran;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    Late,
    NotStarted(String),
    Signal,
    Exit(i32),
    SaidNothing,
    /// It said something, but not the variables.
    NoVariables,
    Unreadable,
}

/// For the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub reason: Reason,
    pub errors: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The app's own, with those of the shell over them. Only the app's own if no attempt worked.
    pub variables: Variables,
    /// Whether these have those of the shell.
    pub is_from_shell: bool,
    /// The attempts that did not work.
    pub failures: Vec<Failure>,
}

/// Who asks, and with what.
#[derive(Debug, Clone, Copy)]
pub struct Seeker<'a> {
    pub system: System,
    /// The app's own variables.
    pub own: &'a Variables,
    /// What the system knows as the person's shell.
    pub shell: Option<&'a str>,
    pub printer: &'a Printer,
    /// Tells the variables from what else the shell says. It has to be another one each time.
    pub mark: &'a str,
}

impl Seeker<'_> {
    pub fn ask(&self, runner: &mut impl Runner) -> Answer {
        let shell = self.shell();
        let whole = self.time();
        let attempts = attempts(shell, self.printer, self.mark);
        let start = runner.now();
        let mut failures = Vec::new();
        for (index, invocation) in attempts.iter().enumerate() {
            let time = match index {
                _ if attempts.len() == 1 => whole,
                0 => Duration::from_millis((whole.as_millis() as u64 / 2).max(1)),
                _ => whole.saturating_sub(runner.now().saturating_sub(start)),
            };
            if time.is_zero() {
                break;
            }
            let ran = runner.run(&Attempt {
                shell: shell.into(),
                name: invocation.name.clone(),
                arguments: invocation.arguments.clone(),
                variables: for_others(self.own, self.system),
                time,
            });
            match self.read(&ran) {
                Ok(variables) => {
                    return Answer {
                        variables,
                        is_from_shell: true,
                        failures,
                    };
                }
                Err(reason) => failures.push(Failure {
                    reason,
                    errors: ran.errors,
                }),
            }
        }
        Answer {
            variables: self.own.clone(),
            is_from_shell: false,
            failures,
        }
    }

    fn shell(&self) -> &str {
        let chosen = self.own.get("SHELL").map(String::as_str);
        let known = self.shell.filter(|shell| *shell != "/bin/false");
        let mut shells = [chosen, known].into_iter().flatten();
        shells
            .find(|shell| !shell.is_empty())
            .unwrap_or(match self.system {
                System::MacOs => "/bin/zsh",
                System::Linux => "/bin/bash",
            })
    }

    /// How long all of it may take.
    fn time(&self) -> Duration {
        let wanted = self.own.get("PASEO_SHELL_ENV_TIMEOUT_MS");
        let wanted = wanted.map_or("", |wanted| wanted.trim_start());
        let wanted = wanted.strip_prefix('+').unwrap_or(wanted);
        let end = wanted.find(|letter: char| !letter.is_ascii_digit());
        let wanted = wanted[..end.unwrap_or(wanted.len())].parse().ok();
        let wanted = wanted.filter(|time| *time > 0);
        wanted.map_or(TIME, Duration::from_millis)
    }

    fn read(&self, ran: &Ran) -> Result<Variables, Reason> {
        match &ran.end {
            End::Late => return Err(Reason::Late),
            End::NotStarted(why) => return Err(Reason::NotStarted(why.clone())),
            End::Signal => return Err(Reason::Signal),
            End::Exit(0) => {}
            End::Exit(code) => return Err(Reason::Exit(*code)),
        }
        if ran.output.is_empty() {
            return Err(Reason::SaidNothing);
        }
        let found = printed::find(&ran.output, self.mark).ok_or(Reason::NoVariables)?;
        let mut found: Variables = serde_json::from_str(found).map_err(|_| Reason::Unreadable)?;
        for name in [
            // The app starts itself in the shell, and these are about that.
            "ELECTRON_RUN_AS_NODE",
            "ELECTRON_NO_ATTACH_CONSOLE",
            // A shell can set one that belongs to another session.
            "XDG_RUNTIME_DIR",
        ] {
            found.remove(name);
        }
        let mut variables = self.own.clone();
        variables.extend(found);
        Ok(variables)
    }
}
