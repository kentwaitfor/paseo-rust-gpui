//! A socket that only the user can open. Whoever connects there needs no password.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::process::getuid;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::net::UnixListener;

use super::files;

/// Longer names do not fit into the system's address of a socket.
const LONGEST: usize = 103;
/// How often to look again if an old socket still answers.
const LOOKS: u32 = 10;
const PAUSE: Duration = Duration::from_millis(50);

/// The file goes away when this is dropped.
pub struct OwnerSocket {
    pub path: PathBuf,
}

impl OwnerSocket {
    /// Where it is. `home` must be absolute, since the name comes from it.
    pub fn place(home: &Path, runtime: Option<&str>) -> PathBuf {
        place(home, runtime, &std::env::temp_dir())
    }

    /// Can wait half a second for an old socket.
    pub fn bind(path: PathBuf) -> io::Result<(Self, UnixListener)> {
        if let Some(folder) = path.parent() {
            own_folder(folder)?;
        }
        remove_old(&path)?;
        // Nobody else can enter the folder, so the socket is private before its mode is set.
        let listener = UnixListener::bind(&path)?;
        let socket = Self { path };
        fs::set_permissions(&socket.path, fs::Permissions::from_mode(0o600))?;
        Ok((socket, listener))
    }
}

impl Drop for OwnerSocket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn place(home: &Path, runtime: Option<&str>, temporary: &Path) -> PathBuf {
    let own = format!("paseo-{}", getuid().as_raw());
    let hash = Sha256::digest(home.as_os_str().as_encoded_bytes());
    let hash: String = hash[..8].iter().map(|byte| format!("{byte:02x}")).collect();
    let name = format!("owner-{hash}.sock");
    let folder = match runtime.map(|path| Path::new(path.trim())) {
        Some(path) if path.is_absolute() => path.join("paseo"),
        _ => temporary.join(&own),
    };
    let path = folder.join(&name);
    if path.as_os_str().len() <= LONGEST {
        path
    } else {
        Path::new("/tmp").join(own).join(name)
    }
}

/// Others can write to the folder above, so a folder that is already there can be a trap.
fn own_folder(folder: &Path) -> io::Result<()> {
    if !folder.exists() {
        files::private_folder(folder)?;
    }
    let found = fs::symlink_metadata(folder)?;
    if !found.is_dir() || found.uid() != getuid().as_raw() {
        return Err(io::Error::other(
            "the folder for the owner socket is not safe",
        ));
    }
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700))
}

/// Removes what a crashed daemon left, and nothing else. Can wait half a second.
pub(super) fn remove_old(path: &Path) -> io::Result<()> {
    let found = match fs::symlink_metadata(path) {
        Ok(found) => found,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if !found.file_type().is_socket() {
        return Err(io::Error::other("something else is where the socket goes"));
    }
    let mut looks = 0;
    loop {
        match UnixStream::connect(path) {
            // A program that a crashed worker was just starting holds the socket for a moment.
            Ok(_) if looks < LOOKS => std::thread::sleep(PAUSE),
            Ok(_) => return Err(io::Error::other("the socket is in use")),
            Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => break,
            Err(error) => return Err(error),
        }
        looks += 1;
    }
    let now = fs::symlink_metadata(path)?;
    if (now.ino(), now.dev()) != (found.ino(), found.dev()) {
        return Err(io::Error::other("the socket changed during the start"));
    }
    fs::remove_file(path)
}

/// In the data folder.
pub const NOTICE: &str = "worker-owner-endpoint.json";

/// Tells other programs about the socket when the supervisor is an old one that does not do it. The file goes away when this is dropped, unless a later daemon wrote it again.
pub struct Notice {
    path: PathBuf,
    text: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record<'a> {
    pid: u32,
    supervisor_pid: u32,
    server_id: &'a str,
    owner_endpoint: &'a Path,
    started_at: String,
}

impl Notice {
    pub fn write(home: &Path, socket: &OwnerSocket, server_id: &str) -> io::Result<Self> {
        let path = home.join(NOTICE);
        let text = serde_json::to_string(&Record {
            pid: std::process::id(),
            supervisor_pid: std::os::unix::process::parent_id(),
            server_id,
            owner_endpoint: &socket.path,
            started_at: format!("{:.3}", jiff::Timestamp::now()),
        })?;
        files::write_private(&path, &text)?;
        Ok(Self { path, text })
    }
}

impl Drop for Notice {
    fn drop(&mut self) {
        if fs::read_to_string(&self.path).is_ok_and(|text| text == self.text) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn the_place_follows_from_the_data_folder() {
        let short = place(Path::new("/h"), Some("/run/user/1"), Path::new("/t"));
        assert_eq!(short.parent(), Some(Path::new("/run/user/1/paseo")));
        let name = short.file_name().unwrap().to_str().unwrap();
        assert_eq!(name.len(), "owner-.sock".len() + 16);
        let own = format!("paseo-{}", getuid().as_raw());
        let relative = place(Path::new("/h"), Some("run"), Path::new("/t"));
        assert_eq!(relative, Path::new("/t").join(&own).join(name));
        let long = Path::new("/t").join("x".repeat(LONGEST));
        let moved = place(Path::new("/h"), None, &long);
        assert_eq!(moved, Path::new("/tmp").join(own).join(name));
    }

    #[tokio::test]
    async fn only_an_abandoned_socket_is_replaced() {
        // The system's own temporary folder has too long a name for a socket on a Mac.
        let folder = TestFolder(PathBuf::from("/tmp").join(uuid::Uuid::new_v4().to_string()));
        let runtime = folder.0.to_str();
        let at = || OwnerSocket::place(Path::new("/h"), runtime);
        let (first, listener) = OwnerSocket::bind(at()).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&first.path), 0o600);
        assert_eq!(mode(first.path.parent().unwrap()), 0o700);
        assert!(OwnerSocket::bind(at()).is_err());
        drop(listener);
        let (second, _listener) = OwnerSocket::bind(at()).unwrap();
        drop(second);
        fs::write(&first.path, "").unwrap();
        assert!(OwnerSocket::bind(at()).is_err());
        assert!(first.path.exists());
    }
}
