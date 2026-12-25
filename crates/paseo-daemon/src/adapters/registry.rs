//! Projects and workspaces on disk, in the files that Paseo uses.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use paseo_core::workspaces::Workspaces;
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::files;

mod labels;

pub use labels::Unsaved;

pub struct Registry {
    folder: PathBuf,
    /// Nobody knows what is on disk, so nothing may be saved until the daemon starts again.
    is_stuck: AtomicBool,
}

impl Registry {
    pub fn new(home: &Path) -> Self {
        Self {
            folder: home.join("projects"),
            is_stuck: AtomicBool::new(false),
        }
    }

    /// A file that is there but cannot be read is an error. Starting without the records would
    /// replace them at the next save.
    pub fn load(&self) -> anyhow::Result<Workspaces> {
        let workspaces = match self.read("workspaces.v2.json")? {
            Some(workspaces) => workspaces,
            // Paseo used this name before version 0.22.
            None => self.read("workspaces.json")?.unwrap_or_default(),
        };
        Ok(Workspaces {
            projects: self.read("projects.json")?.unwrap_or_default(),
            workspaces,
        })
    }

    /// Whether projects and workspaces were saved before.
    pub fn is_complete(&self) -> bool {
        let there = |name| self.folder.join(name).exists();
        there("projects.json") && (there("workspaces.v2.json") || there("workspaces.json"))
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> anyhow::Result<Option<Vec<T>>> {
        let path = self.folder.join(name);
        let text = match std::fs::read_to_string(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            text => text,
        };
        let help = || {
            format!(
                "Workspace registry {} cannot be read. No records were changed. Fix or remove the file, then restart the daemon.",
                path.display()
            )
        };
        serde_json::from_str(&text.with_context(help)?)
            .with_context(help)
            .map(Some)
    }

    /// Saves projects first, so that a crash in between never leaves a workspace without its own.
    pub fn save(&self, known: &Workspaces) -> io::Result<()> {
        if self.is_stuck.load(Ordering::Relaxed) {
            let error = "Workspace registry mutations are blocked until daemon restart";
            return Err(io::Error::other(error));
        }
        files::private_folder(&self.folder)?;
        self.write("projects.json", &known.projects)?;
        self.write("workspaces.v2.json", &known.workspaces)
    }

    fn write(&self, name: &str, records: &impl Serialize) -> io::Result<()> {
        files::write_private(
            &self.folder.join(name),
            &serde_json::to_string_pretty(records)?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_stops_the_start_and_an_old_file_is_read() {
        let home = std::env::temp_dir().join(format!("paseo-registry-{}", uuid::Uuid::new_v4()));
        let registry = Registry::new(&home);
        assert_eq!(registry.load().unwrap(), Workspaces::default());
        std::fs::create_dir_all(home.join("projects")).unwrap();
        let old = r#"[{"workspaceId":"wks_1","projectId":null,"cwd":"/a","kind":"directory",
            "displayName":"a","createdAt":"t","updatedAt":"t","archivedAt":null}]"#;
        std::fs::write(home.join("projects/workspaces.json"), old).unwrap();
        let known = registry.load().unwrap();
        assert_eq!(known.workspaces.len(), 1);
        registry.save(&known).unwrap();
        assert_eq!(registry.load().unwrap(), known);
        std::fs::write(home.join("projects/workspaces.v2.json"), "[{]").unwrap();
        assert!(registry.load().is_err());
        std::fs::remove_dir_all(&home).unwrap();
    }
}
