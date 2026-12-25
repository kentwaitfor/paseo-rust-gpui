//! A lock says which app is the first one, and a socket beside it is where that one listens. The
//! system lets go of the lock however an app ends, so nothing that is left over is in the way.

use std::fs::{self, File, OpenOptions, Permissions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{ffi::OsString, net::Shutdown, thread};

use crate::Launch;

const LOCK: &str = "app.lock";
const SOCKET: &str = "app.sock";
/// Both sides say it first, so that nobody takes something else for the app.
const HELLO: &[u8] = b"paseo-rust-app 1\n";
const HEARD: &[u8] = b"paseo-rust-app heard\n";
/// How long one side waits for the other's words.
const ANSWER: Duration = Duration::from_secs(2);
const PAUSE: Duration = Duration::from_millis(50);
/// More than any path that a system takes.
const LONGEST: u64 = 64 * 1024;

/// What the app does after its start.
#[derive(Debug)]
#[must_use]
pub enum Turn {
    /// It is the only one, and goes on. Whoever starts later comes to it.
    First(First),
    /// The running app knows what to open, and this one ends.
    HandedOver,
}

/// The app that runs, for as long as this is kept.
#[derive(Debug)]
pub struct First {
    listener: UnixListener,
    _lock: File,
}

/// Finds out in the app's own folder whether the app runs already, and tells it about this start.
///
/// The other app may just be starting or ending, so this goes on trying for as long as `patience`.
/// An error says that nobody knows. It never ends the other app.
pub fn start(folder: &Path, launch: &Launch, patience: Duration) -> io::Result<Turn> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(folder.join(LOCK))?;
    let socket = folder.join(SOCKET);
    let start = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => {
                let listener = listen(&socket)?;
                return Ok(Turn::First(First {
                    listener,
                    _lock: lock,
                }));
            }
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(why)) => return Err(why),
        }
        match hand_over(&socket, launch) {
            Ok(()) => return Ok(Turn::HandedOver),
            Err(why) if start.elapsed() >= patience => return Err(why),
            Err(_) => thread::sleep(PAUSE),
        }
    }
}

/// Only whoever has the lock may do this, because it takes the place of an older socket.
fn listen(socket: &Path) -> io::Result<UnixListener> {
    match fs::remove_file(socket) {
        Err(why) if why.kind() != io::ErrorKind::NotFound => return Err(why),
        _ => {}
    }
    let listener = UnixListener::bind(socket)?;
    fs::set_permissions(socket, Permissions::from_mode(0o600))?;
    Ok(listener)
}

fn hand_over(socket: &Path, launch: &Launch) -> io::Result<()> {
    let mut other = connected(UnixStream::connect(socket)?)?;
    other.write_all(HELLO)?;
    if let Some(folder) = launch.folder() {
        other.write_all(folder.as_os_str().as_bytes())?;
    }
    other.shutdown(Shutdown::Write)?;
    let mut answer = Vec::new();
    other.take(HEARD.len() as u64).read_to_end(&mut answer)?;
    if answer == HEARD {
        Ok(())
    } else {
        Err(io::Error::other("the running app gave no answer"))
    }
}

fn connected(stream: UnixStream) -> io::Result<UnixStream> {
    stream.set_read_timeout(Some(ANSWER))?;
    stream.set_write_timeout(Some(ANSWER))?;
    Ok(stream)
}

impl First {
    /// Waits for the next start of the app. An error means that no more can be heard.
    pub fn next(&self) -> io::Result<Launch> {
        loop {
            let (other, _) = self.listener.accept()?;
            // Whoever says something else, or nothing, is no app of ours.
            if let Ok(launch) = hear(other) {
                return Ok(launch);
            }
        }
    }
}

fn hear(other: UnixStream) -> io::Result<Launch> {
    let mut other = connected(other)?;
    let mut said = Vec::new();
    (&other).take(LONGEST).read_to_end(&mut said)?;
    let folder = said
        .strip_prefix(HELLO)
        .ok_or_else(|| io::Error::other("this is not the app"))?;
    let folder = Some(folder).filter(|folder| !folder.is_empty());
    let folder = folder.map(|folder| PathBuf::from(OsString::from_vec(folder.to_vec())));
    other.write_all(HEARD)?;
    Ok(Launch::with_folder(folder))
}
