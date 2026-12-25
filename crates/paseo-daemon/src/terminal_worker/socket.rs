//! Where a worker listens: in the first folder that only the user can open, and whose path is not
//! too long for a socket.

use std::fmt::Write;
use std::fs::{self, DirBuilder, Permissions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::process::getuid;
use sha2::{Digest, Sha256};
use tokio::net::UnixListener;

use super::record::{ProcessId, RecordId, folder, remove};
use crate::adapters::files;

/// How long the path of a socket can be.
const LONGEST: usize = if cfg!(target_os = "linux") { 107 } else { 103 };

pub fn listen(
    home: &Path,
    worker: ProcessId,
    record: &RecordId,
) -> io::Result<(PathBuf, UnixListener)> {
    listen_in(&candidates(home), &name(home, worker, record))
}

pub fn name(home: &Path, worker: ProcessId, record: &RecordId) -> String {
    let home = std::path::absolute(home).unwrap_or_else(|_| home.to_owned());
    let digest = Sha256::digest(home.as_os_str().as_bytes());
    let place = digest.iter().take(8).fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    format!("tw-{place}-{worker}-{}.sock", record.as_str())
}

enum Candidate {
    Own(PathBuf),
    /// In a folder that other users can write to.
    Shared(PathBuf),
}

fn candidates(home: &Path) -> [Candidate; 3] {
    let shared = |root: PathBuf| Candidate::Shared(root.join(format!("paseo-{}", getuid())));
    [
        Candidate::Own(folder(home).join("sock")),
        shared(std::env::temp_dir()),
        shared("/tmp".into()),
    ]
}

fn listen_in(candidates: &[Candidate], name: &str) -> io::Result<(PathBuf, UnixListener)> {
    let mut refused = vec![];
    for candidate in candidates {
        let (Candidate::Own(place) | Candidate::Shared(place)) = candidate;
        let path = place.join(name);
        let length = path.as_os_str().len();
        if length > LONGEST {
            refused.push((path, format!("longer than {LONGEST} bytes")));
            continue;
        }
        if let Err(error) = prepare(candidate) {
            refused.push((path, error.to_string()));
            continue;
        }
        remove(&path)?;
        match UnixListener::bind(&path) {
            Ok(listener) => {
                fs::set_permissions(&path, Permissions::from_mode(0o600))?;
                return Ok((path, listener));
            }
            // Some file systems take folders, but no sockets.
            Err(error) if is_refusal(&error) => {
                refused.push((path, format!("cannot bind a socket here ({error})")));
            }
            Err(error) => return Err(error),
        }
    }
    let mut message = format!(
        "No terminal worker socket path fits {LONGEST} bytes in an owner-only directory that accepts a socket:"
    );
    for (path, reason) in refused {
        let length = path.as_os_str().len();
        let _ = write!(message, "\n  {} ({length} bytes): {reason}", path.display());
    }
    Err(io::Error::other(message))
}

fn is_refusal(error: &io::Error) -> bool {
    use rustix::io::Errno;

    let refusals = [Errno::PERM, Errno::ACCESS, Errno::OPNOTSUPP, Errno::NOTSUP];
    let code = error.raw_os_error();
    refusals.iter().any(|one| code == Some(one.raw_os_error()))
}

fn prepare(candidate: &Candidate) -> io::Result<()> {
    let place = match candidate {
        Candidate::Own(place) => {
            files::private_folder(place)?;
            place
        }
        // Somebody else can have made it first, so it is never changed.
        Candidate::Shared(place) => match DirBuilder::new().mode(0o700).create(place) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => place,
        },
    };
    let found = fs::symlink_metadata(place)?;
    let own = getuid().as_raw();
    let problem = if found.is_symlink() {
        "is a symlink".into()
    } else if !found.is_dir() {
        "is not a directory".into()
    } else if found.uid() != own {
        format!("is owned by uid {}, not {own}", found.uid())
    } else if found.mode() & 0o777 != 0o700 {
        format!("has mode {:o}, not 700", found.mode() & 0o777)
    } else {
        return Ok(());
    };
    Err(io::Error::other(problem))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::adapters::files::TestFolder;

    #[tokio::test]
    async fn a_worker_listens_in_the_first_folder_that_nobody_else_can_open() {
        let place = TestFolder::short();
        let place = &place.0;
        let at = |name: &str| place.join(name);
        let long = at(&"l".repeat(LONGEST));
        let open = at("open");
        fs::create_dir(&open).unwrap();
        fs::set_permissions(&open, Permissions::from_mode(0o755)).unwrap();
        fs::write(at("file"), "").unwrap();
        symlink(place, at("link")).unwrap();
        let mut candidates = vec![
            Candidate::Own(long),
            Candidate::Shared(open.clone()),
            Candidate::Shared(at("file")),
            Candidate::Shared(at("link")),
        ];
        let error = listen_in(&candidates, "a.sock").unwrap_err().to_string();
        let reasons = [
            "longer than",
            "has mode 755, not 700",
            "is not a directory",
            "is a symlink",
        ];
        for reason in reasons {
            assert!(error.contains(reason), "{error}");
        }
        candidates.push(Candidate::Shared(at("good")));
        // Something old is in the way.
        fs::create_dir(at("good")).unwrap();
        fs::set_permissions(at("good"), Permissions::from_mode(0o700)).unwrap();
        fs::write(at("good/a.sock"), "").unwrap();
        let (path, _listener) = listen_in(&candidates, "a.sock").unwrap();
        assert_eq!(path, at("good/a.sock"));
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&open).unwrap().mode() & 0o777, 0o755);
    }
}
