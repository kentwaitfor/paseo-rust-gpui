//! The copy of this program that workers run from. An update replaces the program itself, but a
//! worker still has to start the next terminal afterwards.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::record::{self, folder};
use crate::adapters::files;

/// Is written last. A folder without it is half a copy.
const MARK: &str = "paseo-terminal-worker-runtime.json";
const DRAFT: &str = ".tmp-";
const PROGRAM: &str = "paseo-daemon";

/// What a worker is started from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copied {
    pub program: PathBuf,
    /// The name of its folder.
    pub runtime: String,
}

/// Copies the program into the data folder, unless the same one is there already.
pub fn copy(home: &Path, program: &Path) -> io::Result<Copied> {
    let root = folder(home);
    files::private_folder(&root)?;
    let digest = Sha256::digest(fs::read(program)?);
    let digest: String = digest
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let version = env!("CARGO_PKG_VERSION");
    let runtime = format!("{version}-{digest}");
    let place = root.join(&runtime);
    let copied = Copied {
        program: place.join(PROGRAM),
        runtime: runtime.clone(),
    };
    if place.join(MARK).exists() {
        return Ok(copied);
    }
    // Half a copy, which no worker can run from.
    remove_all(&place)?;
    let draft = root.join(format!("{DRAFT}{runtime}-{}", Uuid::new_v4()));
    let made = (|| {
        files::private_folder(&draft)?;
        fs::copy(program, draft.join(PROGRAM))?;
        let copied_at = format!("{:.3}", jiff::Timestamp::now());
        let mark = json!({"paseoVersion": version, "copiedAt": copied_at});
        fs::write(draft.join(MARK), format!("{mark}\n"))?;
        fs::rename(&draft, &place)
    })();
    if let Err(error) = made {
        let _ = remove_all(&draft);
        // Another daemon was faster.
        if !place.join(MARK).exists() {
            return Err(error);
        }
    }
    Ok(copied)
}

/// Deletes the copies that no record names, and none if there is a record that nobody can read.
pub fn prune(home: &Path) -> io::Result<()> {
    let records = record::all(home)?;
    if !records.unreadable.is_empty() {
        return Ok(());
    }
    let runtimes = records
        .found
        .into_iter()
        .filter_map(|one| one.record.runtime);
    let used: HashSet<_> = runtimes.collect();
    let root = folder(home);
    let entries = match fs::read_dir(&root) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let place = entry?.path();
        let name = place.file_name().unwrap_or_default().to_string_lossy();
        let is_copy = name.starts_with(DRAFT) || place.join(MARK).exists();
        if !is_copy || used.contains(&*name) {
            continue;
        }
        // What is left if this stops halfway must not look like a copy.
        let doomed = root.join(format!("{DRAFT}{}", Uuid::new_v4()));
        let removed = fs::rename(&place, &doomed).and_then(|()| remove_all(&doomed));
        if let Err(error) = removed {
            tracing::warn!(%error, "cannot remove a copy for terminal workers");
        }
    }
    Ok(())
}

fn remove_all(place: &Path) -> io::Result<()> {
    match fs::remove_dir_all(place) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::record::tests::record;
    use super::super::record::{ProcessId, path_of, write};
    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn copies_stay_as_long_as_a_worker_needs_them() {
        let home = TestFolder::new();
        let home = &home.0;
        let program = home.join("p");
        fs::write(&program, "one").unwrap();
        let one = copy(home, &program).unwrap();
        assert_eq!(copy(home, &program).unwrap(), one);
        assert_eq!(fs::read_to_string(&one.program).unwrap(), "one");
        fs::write(&program, "two").unwrap();
        let two = copy(home, &program).unwrap();
        assert_ne!(one, two);
        let half = folder(home).join(format!("{DRAFT}x"));
        fs::create_dir(&half).unwrap();
        let other = folder(home).join("sock");
        fs::create_dir(&other).unwrap();

        let own = path_of(home, ProcessId::own());
        fs::write(&own, "{ not json").unwrap();
        prune(home).unwrap();
        assert!(one.program.exists() && half.exists());

        let mut record = record(home, "a", ProcessId::own());
        record.runtime = Some(two.runtime.clone());
        write(&own, &record).unwrap();
        prune(home).unwrap();
        assert!(!one.program.exists() && !half.exists());
        assert!(two.program.exists() && other.exists());
    }
}
