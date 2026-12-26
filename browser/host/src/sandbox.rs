//! Whether this system lets Chromium confine its programs.
//!
//! Chromium asks for that itself, but it ends with a crash where the answer is no. This finds out before, so that the
//! app can say what is wrong.

/// The first argument of the copy of this program that tries it. The try changes the whole program, and a system such
/// as Ubuntu allows it for each program by its path.
pub const TRY: &str = "--try-sandbox";

pub fn is_there() -> bool {
    use std::process::{Command, Stdio};

    // On Linux this names the file that runs, also when another one took its place.
    let program = if cfg!(target_os = "linux") {
        Ok("/proc/self/exe".into())
    } else {
        std::env::current_exe()
    };
    let Ok(program) = program else { return false };
    Command::new(program)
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

/// Ask for a sandbox that forbids everything. A Mac always has one, except inside of another one.
#[cfg(target_os = "macos")]
pub fn attempt() -> bool {
    use std::ffi::{c_char, c_int};

    unsafe extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    }

    let mut error = std::ptr::null_mut();
    // SAFETY: the profile is a string that ends with a zero. The error stays until the program ends, which is now.
    unsafe { sandbox_init(c"(version 1)(deny default)".as_ptr(), 0, &mut error) == 0 }
}
