//! Whether this system lets Chromium confine its programs.
//!
//! Chromium asks for that itself, but it ends with a crash where the answer is no. This finds out before, so that the
//! app can say what is wrong.

/// The first argument of the copy of this program that tries it. The try changes the whole program, and a system such
/// as Ubuntu allows it for each program by its path.
pub const TRY: &str = "--try-sandbox";

#[cfg(target_os = "linux")]
pub fn is_there() -> bool {
    use std::process::{Command, Stdio};

    Command::new("/proc/self/exe")
        .arg(TRY)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Do what Chromium does to confine a program: give it a user, a list of programs and a network of its own.
#[cfg(target_os = "linux")]
pub fn attempt() -> bool {
    use rustix::thread::{UnshareFlags, unshare_unsafe};

    // Ubuntu lets every program have a user of its own, and then allows that user nothing. So these are two steps.
    [
        UnshareFlags::NEWUSER,
        UnshareFlags::NEWPID | UnshareFlags::NEWNET,
    ]
    .into_iter()
    // SAFETY: this program has one thread and ends right after. No open files are taken apart.
    .all(|own| unsafe { unshare_unsafe(own) }.is_ok())
}

/// Other systems always have one.
#[cfg(not(target_os = "linux"))]
pub fn is_there() -> bool {
    true
}

#[cfg(not(target_os = "linux"))]
pub fn attempt() -> bool {
    true
}
