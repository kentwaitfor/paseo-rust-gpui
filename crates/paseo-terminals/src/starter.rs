//! Becomes the program of a terminal. A new process has to make the terminal its own before it is
//! that program, so the daemon starts itself in this mode first.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use rustix::process::{ioctl_tiocsctty, setsid};
use tokio::signal::unix::{SignalKind, signal};

/// How to start a program that calls [`become_program`] with what comes after these arguments.
#[derive(Debug, Clone)]
pub struct Starter {
    pub program: PathBuf,
    pub arguments: Vec<OsString>,
}

/// `arguments` are the folder, the program and its arguments, as [`Starter`] got them. The terminal
/// is this process's stdin, stdout and stderr. Returns only if the program cannot start.
pub fn become_program(arguments: impl Iterator<Item = OsString>) -> ExitCode {
    let reason = start(arguments);
    // Paseo's words, which are those of the system. On macOS it says nothing.
    if cfg!(target_os = "linux") {
        eprintln!("{reason}");
    }
    ExitCode::FAILURE
}

fn start(mut arguments: impl Iterator<Item = OsString>) -> String {
    let (Some(folder), Some(program)) = (arguments.next(), arguments.next()) else {
        return "The folder or the program is missing.".into();
    };
    if let Err(error) = take_terminal() {
        return format!("The terminal cannot be used: {error}");
    }
    if let Err(error) = std::env::set_current_dir(folder) {
        return format!("chdir(2) failed.: {}", words(&error));
    }
    let error = Command::new(program).args(arguments).exec();
    format!("execvp(3) failed.: {}", words(&error))
}

fn take_terminal() -> io::Result<()> {
    setsid()?;
    ioctl_tiocsctty(io::stdin())?;
    forget_ignored_signals()
}

/// A program keeps ignoring the signals that the one before it ignored, such as those of `nohup`.
/// It does not keep handlers, so every signal gets one here.
fn forget_ignored_signals() -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()?;
    let _context = runtime.enter();
    for number in 1..32 {
        // Some cannot be handled, and those cannot be ignored either or are never ignored.
        drop(signal(SignalKind::from_raw(number)));
    }
    Ok(())
}

/// Without the number that Rust adds.
fn words(error: &io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error")
        .next()
        .unwrap_or_default()
        .to_owned()
}
