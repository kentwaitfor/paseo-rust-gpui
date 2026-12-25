use std::fs::{self, File, FileTimes};
use std::io::{ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::Unread;
use crate::adapters::files;
use crate::adapters::git::command::{Call, run};

/// How many files one command is asked about.
const AT_ONCE: usize = 64;

/// A copy of a repository's index, which Git may change without anybody noticing. It is deleted when this
/// is dropped.
pub struct PrivateIndex {
    folder: PathBuf,
    pub file: PathBuf,
}

impl PrivateIndex {
    pub async fn copy(root: &str) -> std::result::Result<Self, Unread> {
        let place = run(root, &["rev-parse", "--git-path", "index"])
            .await?
            .text();
        let source = Path::new(root).join(place.trim_end_matches('\n'));
        let name = format!("paseo-comparison-index-{}", uuid::Uuid::new_v4());
        let folder = std::env::temp_dir().join(name);
        let index = Self {
            file: folder.join("index"),
            folder,
        };
        files::private_folder(&index.folder)?;
        match copy_file(&source, &index.file) {
            // A new repository has no index until something is added.
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let empty = Call::new(root, &["read-tree", "--empty"]);
                empty.index(Some(&index.file)).run().await?;
            }
            done => done?,
        }
        Ok(index)
    }

    /// The hash of everything that the index has.
    pub async fn tree(&self, root: &str) -> std::result::Result<String, Unread> {
        let write = Call::new(root, &["write-tree"]).index(Some(&self.file));
        Ok(write.run().await?.text().trim().to_owned())
    }

    /// Git only compares files that the index knows. A file that was removed from the index but is still in
    /// the folder would seem deleted, so a copy gets such files back from `base`. `None` if there is none.
    pub async fn with_forgotten(
        root: &str,
        base: &str,
    ) -> std::result::Result<Option<Self>, Unread> {
        let unknown = ["ls-files", "-z", "--others", "--exclude-standard"];
        let unknown = run(root, &unknown).await?.text();
        let unknown: Vec<&str> = unknown.split_terminator('\0').collect();
        let mut known = String::new();
        for paths in unknown.chunks(AT_ONCE) {
            let list = Call::new(root, &["ls-tree", "-r", "-z", base]);
            known += &list.about(paths.iter().copied()).run().await?.text();
        }
        if known.is_empty() {
            return Ok(None);
        }
        let index = Self::copy(root).await?;
        let add = Call::new(root, &["update-index", "-z", "--index-info"]);
        add.input(known).index(Some(&index.file)).run().await?;
        Ok(Some(index))
    }
}

impl Drop for PrivateIndex {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// Git looks into a file again only if the file is as new as the index. So the copy must not be newer than
/// its source, or a change in the same moment would be missed.
fn copy_file(source: &Path, copy: &Path) -> Result<()> {
    let modified = fs::metadata(source)?.modified()?;
    // `fs::copy` clones the file, and macOS tells that as a change of the source.
    fs::write(copy, fs::read(source)?)?;
    let since = modified.duration_since(SystemTime::UNIX_EPOCH);
    let whole = Duration::from_secs(since.unwrap_or_default().as_secs());
    let times = FileTimes::new().set_modified(SystemTime::UNIX_EPOCH + whole);
    File::options().write(true).open(copy)?.set_times(times)
}
