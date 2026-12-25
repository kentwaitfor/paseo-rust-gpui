//! Labels on disk. They are in one file and the workspaces that have them in another, so a note
//! about each change tells how to undo it after a crash.

use std::fs;
use std::io;
use std::sync::atomic::Ordering;

use anyhow::Context;
use paseo_core::workspaces::labels::Label;
use paseo_core::workspaces::{Workspace, Workspaces};
use serde::{Deserialize, Serialize};

use super::Registry;

const LABELS: &str = "workspace-labels.json";
const NOTE: &str = "workspace-labels.transaction.json";
const WORKSPACES: &str = "workspaces.v2.json";

/// Why a change of labels was not saved.
#[derive(Debug, thiserror::Error)]
pub enum Unsaved {
    /// Everything is as before.
    #[error("{0}")]
    Undone(#[from] io::Error),
    #[error("Workspace label storage outcome is uncertain; restart the daemon before retrying")]
    Uncertain,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Prepared,
    /// Both files are saved. Only the note is left to be deleted.
    Committed,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    phase: Phase,
    before_labels: Vec<Label>,
    after_labels: Vec<Label>,
    before_workspaces: Vec<State>,
    after_workspaces: Vec<State>,
}

/// What a change of labels changes in a workspace.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    workspace_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    labels: Vec<String>,
    updated_at: String,
}

impl State {
    fn of(workspace: &Workspace) -> Self {
        Self {
            workspace_id: workspace.workspace_id.clone(),
            labels: workspace.labels.clone(),
            updated_at: workspace.updated_at.clone(),
        }
    }
}

impl Registry {
    /// The labels. If the daemon stopped in the middle of a change, takes it back, also in `known`.
    pub fn load_labels(&self, known: &mut Workspaces) -> anyhow::Result<Vec<Label>> {
        let help = || format!("{} cannot be read", self.folder.join(NOTE).display());
        match self.note().with_context(help)? {
            Some(note) if note.phase == Phase::Prepared => {
                for state in &note.before_workspaces {
                    let mut workspaces = known.workspaces.iter_mut();
                    let found = workspaces.find(|one| one.workspace_id == state.workspace_id);
                    if let Some(workspace) = found {
                        workspace.labels.clone_from(&state.labels);
                        workspace.updated_at.clone_from(&state.updated_at);
                    }
                }
                self.undo(&note, known)?;
                Ok(note.before_labels)
            }
            note => {
                let labels = self.read(LABELS)?.unwrap_or_default();
                if note.is_some() {
                    let _ = self.forget_note();
                }
                Ok(labels)
            }
        }
    }

    /// Saves labels and the workspaces that have them, or neither of them.
    pub fn save_labels(
        &self,
        labels: (&[Label], &[Label]),
        known: &Workspaces,
        next: &Workspaces,
    ) -> Result<(), Unsaved> {
        self.check_labels()?;
        let changed = known.workspaces.iter().zip(&next.workspaces);
        let changed: Vec<_> = changed.filter(|(before, after)| before != after).collect();
        let mut note = Note {
            phase: Phase::Prepared,
            before_labels: labels.0.to_vec(),
            after_labels: labels.1.to_vec(),
            before_workspaces: changed.iter().map(|(one, _)| State::of(one)).collect(),
            after_workspaces: changed.iter().map(|(_, one)| State::of(one)).collect(),
        };
        let mut save = || {
            self.write(NOTE, &note)?;
            self.write(LABELS, &note.after_labels)?;
            if !changed.is_empty() {
                self.write(WORKSPACES, &next.workspaces)?;
            }
            note.phase = Phase::Committed;
            self.write(NOTE, &note)
        };
        if let Err(error) = save() {
            let undone = match self.note() {
                Ok(None) => true,
                Ok(Some(note)) if note.phase == Phase::Prepared => self.undo(&note, known).is_ok(),
                _ => false,
            };
            if !undone {
                self.is_stuck.store(true, Ordering::Relaxed);
                return Err(Unsaved::Uncertain);
            }
            return Err(error.into());
        }
        let _ = self.forget_note();
        Ok(())
    }

    /// Whether labels can still be changed.
    pub fn check_labels(&self) -> Result<(), Unsaved> {
        match self.is_stuck.load(Ordering::Relaxed) {
            true => Err(Unsaved::Uncertain),
            false => Ok(()),
        }
    }

    /// Saves what was there before a change. `known` is that already.
    fn undo(&self, note: &Note, known: &Workspaces) -> io::Result<()> {
        self.write(LABELS, &note.before_labels)?;
        self.write(WORKSPACES, &known.workspaces)?;
        self.forget_note()
    }

    fn note(&self) -> io::Result<Option<Note>> {
        match fs::read_to_string(self.folder.join(NOTE)) {
            Ok(text) => Ok(Some(serde_json::from_str(&text)?)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn forget_note(&self) -> io::Result<()> {
        fs::remove_file(self.folder.join(NOTE))
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use paseo_core::workspaces::labels::Color;
    use serde_json::json;

    use super::*;

    struct Home(PathBuf);

    impl Home {
        fn new() -> Self {
            let name = format!("paseo-labels-{}", uuid::Uuid::new_v4());
            Self(std::env::temp_dir().join(name))
        }

        fn file(&self, name: &str) -> PathBuf {
            self.0.join("projects").join(name)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn known(labels: &[&str]) -> Workspaces {
        let workspace = json!({
            "workspaceId": "w", "projectId": null, "cwd": "/a", "kind": "directory",
            "displayName": "a", "createdAt": "t", "updatedAt": "t", "archivedAt": null,
            "labels": labels,
        });
        Workspaces {
            projects: vec![],
            workspaces: vec![serde_json::from_value(workspace).unwrap()],
        }
    }

    fn label(name: &str) -> Label {
        Label {
            name: name.into(),
            color: Color::Red,
        }
    }

    fn load(home: &Path) -> (Workspaces, Vec<Label>) {
        let registry = Registry::new(home);
        let mut known = registry.load().unwrap();
        let labels = registry.load_labels(&mut known).unwrap();
        (known, labels)
    }

    #[test]
    fn a_change_that_did_not_get_through_is_taken_back() {
        let home = Home::new();
        let registry = Registry::new(&home.0);
        let (before, after) = (known(&["a"]), known(&["b"]));
        let labels = ([label("a")], [label("b")]);
        registry.save(&before).unwrap();
        // A folder in the way of the file with the labels.
        fs::create_dir_all(home.file(LABELS).join("x")).unwrap();
        let failed = registry.save_labels((&labels.0, &labels.1), &before, &after);
        // The labels from before cannot be saved either.
        assert!(matches!(failed, Err(Unsaved::Uncertain)));
        assert!(registry.save(&after).is_err());

        fs::remove_dir_all(home.file(LABELS)).unwrap();
        assert_eq!(load(&home.0), (before.clone(), labels.0.to_vec()));
        assert!(!home.file(NOTE).exists());

        let registry = Registry::new(&home.0);
        let saved = registry.save_labels((&labels.0, &labels.1), &before, &after);
        assert!(saved.is_ok() && !home.file(NOTE).exists());
        assert_eq!(load(&home.0), (after, labels.1.to_vec()));
    }

    #[test]
    fn a_note_about_a_finished_change_only_goes() {
        let home = Home::new();
        Registry::new(&home.0).save(&known(&["b"])).unwrap();
        fs::write(home.file(LABELS), r#"[{"name":"b","color":"red"}]"#).unwrap();
        let note = json!({
            "phase": "committed", "beforeLabels": [], "afterLabels": [],
            "beforeWorkspaces": [{ "workspaceId": "w", "updatedAt": "old" }],
            "afterWorkspaces": [],
        });
        fs::write(home.file(NOTE), note.to_string()).unwrap();
        assert_eq!(load(&home.0), (known(&["b"]), vec![label("b")]));
        assert!(!home.file(NOTE).exists());
    }
}
