//! Starts other programs. The whole daemon does it only here, which `clippy.toml` makes sure of.
//!
//! macOS cannot open a pipe that programs do not inherit in one step. A program that another thread starts at that
//! moment gets the pipe too, and then it stays open until that program ends. So whoever reads what `git` or `ps`
//! prints could wait for an agent. Paseo starts all its programs in one thread.
//!
//! The process that has the terminals does not need this: it opens one terminal after the other, and starts nothing
//! else meanwhile.

use std::io;
use std::process::{Output, Stdio};
use std::sync::{Mutex, PoisonError};

pub trait Start {
    type Child;

    fn start(&mut self) -> io::Result<Self::Child>;
}

impl Start for std::process::Command {
    type Child = std::process::Child;

    #[expect(clippy::disallowed_methods, reason = "it is the only place")]
    fn start(&mut self) -> io::Result<Self::Child> {
        alone(|| self.spawn())
    }
}

impl Start for tokio::process::Command {
    type Child = tokio::process::Child;

    #[expect(clippy::disallowed_methods, reason = "it is the only place")]
    fn start(&mut self) -> io::Result<Self::Child> {
        alone(|| self.spawn())
    }
}

/// Starts a program and reads everything that it prints.
pub fn output_of(
    command: &mut tokio::process::Command,
) -> impl Future<Output = io::Result<Output>> + use<> {
    let child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .start();
    async { child?.wait_with_output().await }
}

/// Does something while no program starts. Whatever opens a pipe or a socket that must not stay open in another
/// program needs it.
pub fn alone<T>(start: impl FnOnce() -> T) -> T {
    static STARTING: Mutex<()> = Mutex::new(());
    // Linux can do it in one step.
    let _alone =
        cfg!(target_os = "macos").then(|| STARTING.lock().unwrap_or_else(PoisonError::into_inner));
    start()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::process::Command;

    use super::*;

    /// The pipes that a new program has besides its own input and output.
    fn foreign_pipes() -> Vec<String> {
        let mut list = Command::new("ls");
        let list = list.args(["-l", "/dev/fd/"]).stdin(Stdio::null());
        let list = list.stdout(Stdio::piped()).stderr(Stdio::piped());
        let listed = list.start().unwrap().wait_with_output().unwrap();
        let listed = String::from_utf8(listed.stdout).unwrap();
        let is_own = |line: &str| [" 0", " 1", " 2"].iter().any(|own| line.ends_with(own));
        let pipes = listed.lines().filter(|line| line.starts_with('p'));
        pipes
            .filter(|line| !is_own(line))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn a_program_gets_no_pipe_of_one_that_starts_at_the_same_time() {
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..100 {
                        assert_eq!(foreign_pipes(), Vec::<String>::new());
                    }
                });
            }
        });
    }
}
