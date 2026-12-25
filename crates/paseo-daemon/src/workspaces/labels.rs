//! Labels of workspaces, saved together with the workspaces that have them.

use paseo_core::workspaces::Workspaces;
use paseo_core::workspaces::labels::{Change, Color, Journal, Label, LabelError, News};

use super::Directory;
use crate::adapters::registry::Unsaved;
use crate::agents::now;
use crate::updates::Update;

pub struct Labels {
    known: Vec<Label>,
    journal: Journal,
}

impl Labels {
    pub fn new(known: Vec<Label>) -> Self {
        Self {
            known,
            journal: Journal::new(uuid::Uuid::new_v4().to_string()),
        }
    }
}

/// A change of a label, for clients that keep a copy.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelNews {
    pub count: String,
    pub seq: u64,
    pub change: Change,
}

#[derive(Debug, thiserror::Error)]
pub enum LabelsError {
    #[error(transparent)]
    Refused(#[from] LabelError),
    #[error(transparent)]
    Unsaved(#[from] Unsaved),
}

impl LabelsError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(error) => error.code(),
            Self::Unsaved(Unsaved::Uncertain) => "workspace_label_storage_uncertain",
            Self::Unsaved(Unsaved::Undone(_)) => "workspace_label_failed",
        }
    }
}

impl Directory {
    /// What is new after a number of a count, or all labels. Also the count and its last number.
    pub async fn label_news(&self, after: Option<(&str, u64)>) -> (News, String, u64) {
        let labels = self.labels.lock().await;
        let journal = &labels.journal;
        let news = journal.read(&labels.known, after);
        (news, journal.count.clone(), journal.last)
    }

    /// Puts a label on a workspace or takes it off. Returns it as it is known, and all labels that
    /// the workspace has now.
    pub async fn set_label(
        &self,
        id: &str,
        label: Label,
        on: bool,
    ) -> Result<(Label, Vec<String>), LabelsError> {
        self.change_labels(|labels, known| {
            let (label, is_new) = known.set_label(labels, id, label, on, &now())?;
            let mut workspaces = known.workspaces.iter();
            let workspace = workspaces.find(|one| one.workspace_id == id);
            let there = workspace.map(|one| one.labels.clone()).unwrap_or_default();
            let change = is_new.then(|| Change::Set {
                label: label.clone(),
                before: None,
            });
            Ok(((label, there), change))
        })
        .await
    }

    /// Returns the label, and how many workspaces have another name on them now.
    pub async fn edit_label(
        &self,
        name: &str,
        new_name: Option<&str>,
        color: Option<Color>,
    ) -> Result<(Label, usize), LabelsError> {
        self.change_labels(|labels, known| {
            let edited = known.edit_label(labels, name, new_name, color, &now())?;
            Ok(((edited.label, edited.workspaces), edited.change))
        })
        .await
    }

    /// Returns from how many workspaces the label is gone.
    pub async fn delete_label(&self, name: &str) -> Result<usize, LabelsError> {
        self.change_labels(|labels, known| {
            let (gone, workspaces) = known.delete_label(labels, name, &now())?;
            Ok((workspaces, gone.map(Change::Gone)))
        })
        .await
    }

    /// How many workspaces have a label.
    pub async fn count_labeled(&self, name: &str) -> Result<usize, LabelsError> {
        self.change_labels(|_, known| Ok((known.count_labeled(name)?, None)))
            .await
    }

    async fn change_labels<T>(
        &self,
        change: impl FnOnce(&mut Vec<Label>, &mut Workspaces) -> Result<(T, Option<Change>), LabelError>,
    ) -> Result<T, LabelsError> {
        let mut labels = self.labels.lock().await;
        let mut known = self.known.lock().await;
        self.registry.check_labels()?;
        let (mut new_labels, mut next) = (labels.known.clone(), known.clone());
        let (result, change) = change(&mut new_labels, &mut next)?;
        let workspaces = known.workspaces.iter().zip(&next.workspaces);
        let workspaces = workspaces.filter(|(before, after)| before != after);
        let changed: Vec<_> = workspaces
            .map(|(_, one)| one.workspace_id.clone())
            .collect();
        if !changed.is_empty() || new_labels != labels.known {
            let both = (&*labels.known, &*new_labels);
            tokio::task::block_in_place(|| self.registry.save_labels(both, &known, &next))?;
            labels.known = new_labels;
            *known = next;
        }
        drop(known);
        for id in changed {
            self.publish(Update::Workspace(id));
        }
        if let Some(change) = change {
            let seq = labels.journal.add(change.clone());
            self.publish(Update::Label(Box::new(LabelNews {
                count: labels.journal.count.clone(),
                seq,
                change,
            })));
        }
        Ok(result)
    }
}
