//! Copies repositories from other machines.

use std::io;
use std::path::Path;
use std::time::Duration;

use paseo_core::remotes::Source;
use tokio::fs;

use super::command::{Call, Failure};
use crate::adapters::folder::said;

const LIMIT: Duration = Duration::from_secs(5 * 60);
/// Paseo's name for a folder with a clone that is not whole yet.
const UNFINISHED: &str = ".paseo-clone-";

/// Why there is no clone. The texts are Paseo's, because clients show them.
#[derive(Debug, thiserror::Error)]
pub enum NotCloned {
    #[error("Resolved checkout path must stay inside the target directory")]
    Outside,
    #[error("Checkout path already exists: {0}")]
    Exists(String),
    #[error("{0}")]
    Folder(String),
    #[error(transparent)]
    Git(#[from] Failure),
}

/// Clones a repository to `root`, which is in the folder `parent`. Nothing is there before the clone is whole.
pub async fn clone(source: &Source, parent: &str, root: &str) -> Result<(), NotCloned> {
    let (above, path) = (Path::new(parent), Path::new(root));
    if !path.starts_with(above) {
        return Err(NotCloned::Outside);
    }
    ensure(above).await?;
    match fs::symlink_metadata(path).await {
        Ok(_) => return Err(NotCloned::Exists(root.to_owned())),
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(failed("lstat", path)(error));
        }
        Err(_) => {}
    }
    let unfinished = unfinished(above).await?;
    let cloned = async {
        let mut args = vec!["clone"];
        // An address is always passed as an address.
        if source.address.starts_with('-') {
            args.push("--");
        }
        args.extend([&*source.address, &*unfinished]);
        let clone = Call::new(parent, &args).changes_within(LIMIT);
        clone.run().await?;
        let moved = fs::rename(&unfinished, path).await;
        moved.map_err(failed("rename", Path::new(&unfinished)))
    };
    let cloned = cloned.await;
    if cloned.is_err()
        && let Err(error) = fs::remove_dir_all(&unfinished).await
    {
        tracing::warn!(%error, "a part of a clone was not deleted");
    }
    cloned
}

fn failed(call: &'static str, path: &Path) -> impl FnOnce(io::Error) -> NotCloned {
    move |error| NotCloned::Folder(said(&error, call, path))
}

/// Makes a folder and those above it, unless it is there.
async fn ensure(folder: &Path) -> Result<(), NotCloned> {
    match fs::metadata(folder).await {
        Ok(found) if found.is_dir() => return Ok(()),
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(failed("stat", folder)(error));
        }
        _ => {}
    }
    let made = fs::create_dir_all(folder).await;
    // The error is about the first folder that was missing.
    let above = folder.ancestors().take_while(|path| !path.exists());
    made.map_err(failed("mkdir", above.last().unwrap_or(folder)))
}

/// A new folder that only the user can read, as Paseo makes it.
async fn unfinished(parent: &Path) -> Result<String, NotCloned> {
    loop {
        let name = format!("{UNFINISHED}{:08x}", rand::random::<u32>());
        let path = parent.join(name);
        match fs::DirBuilder::new().mode(0o700).create(&path).await {
            Ok(()) => return Ok(path.to_string_lossy().into_owned()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(failed("mkdtemp", &path)(error)),
        }
    }
}
