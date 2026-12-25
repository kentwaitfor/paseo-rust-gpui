//! "Manage labels": the labels of a daemon, and changing or deleting one of them.

use crate::labels::{Catalog, Label, LabelColor, LabelKey, LabelName};

/// A change of a label for all workspaces that have it. At least one part changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelChange {
    pub label: LabelName,
    pub new_name: Option<LabelName>,
    pub new_color: Option<LabelColor>,
}

/// A label while the user writes in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// The one that it changes.
    label: LabelKey,
    /// As it is written so far.
    pub name: String,
    pub color: LabelColor,
}

/// What the user sees of the labels, and does with them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Managing {
    query: String,
    draft: Option<Draft>,
    /// The daemon has not answered yet, or the user has not.
    is_busy: bool,
    problem: Option<String>,
}

impl Managing {
    pub const fn draft(&self) -> Option<&Draft> {
        self.draft.as_ref()
    }

    pub const fn is_busy(&self) -> bool {
        self.is_busy
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn search(&mut self, text: &str) {
        text.clone_into(&mut self.query);
    }

    /// Those that fit what the user looks for, in the order of the daemon.
    pub fn labels<'a>(&self, catalog: &'a Catalog) -> Vec<&'a Label> {
        let query = self.query.trim().to_lowercase();
        let fits = |own: &&Label| own.name.as_str().to_lowercase().contains(&query);
        catalog.all().iter().filter(fits).collect()
    }

    /// The label that the draft changes, as it is now. `None` if somebody deleted it.
    pub fn edited<'a>(&self, catalog: &'a Catalog) -> Option<&'a Label> {
        let draft = self.draft.as_ref()?;
        let mut all = catalog.all().iter();
        all.find(|own| own.name.key() == draft.label)
    }

    pub fn edit(&mut self, label: &Label) {
        if !self.is_busy {
            self.draft = Some(Draft {
                label: label.name.key(),
                name: label.name.as_str().into(),
                color: label.color,
            });
            self.problem = None;
        }
    }

    pub fn write_name(&mut self, name: &str) {
        if let Some(draft) = &mut self.draft {
            name.clone_into(&mut draft.name);
        }
    }

    pub fn choose_color(&mut self, color: LabelColor) {
        if let Some(draft) = &mut self.draft {
            draft.color = color;
        }
    }

    /// Back to the list, without a change.
    pub fn go_back(&mut self) {
        if !self.is_busy {
            self.draft = None;
            self.problem = None;
        }
    }

    /// The user is done with all of it. What the daemon works on goes on.
    pub fn close(&mut self) {
        if !self.is_busy {
            *self = Self::default();
        }
    }

    /// What there is to save. `None` without a name, or if nothing is different.
    pub fn change(&self, catalog: &Catalog) -> Option<LabelChange> {
        let (draft, label) = (self.draft.as_ref()?, self.edited(catalog)?);
        let name = LabelName::new(&draft.name)?;
        let change = LabelChange {
            label: label.name.clone(),
            new_name: Some(name).filter(|name| *name != label.name),
            new_color: Some(draft.color).filter(|color| *color != label.color),
        };
        (change.new_name.is_some() || change.new_color.is_some()).then_some(change)
    }

    /// Begins to save. Tell [`Self::settle`] what came of it.
    pub fn save(&mut self, catalog: &Catalog) -> Option<LabelChange> {
        let change = self.change(catalog).filter(|_| !self.is_busy)?;
        self.begin();
        Some(change)
    }

    /// Begins to delete the label. First the daemon tells how many workspaces have it, then the
    /// user is asked. Tell [`Self::settle`] what came of it.
    pub fn delete(&mut self, catalog: &Catalog) -> Option<LabelName> {
        let label = self.edited(catalog).filter(|_| !self.is_busy)?;
        let name = label.name.clone();
        self.begin();
        Some(name)
    }

    fn begin(&mut self) {
        self.is_busy = true;
        self.problem = None;
    }

    /// If it did not work, all stays as the user wrote it.
    pub fn settle(&mut self, end: End) {
        self.is_busy = false;
        match end {
            End::Done => self.draft = None,
            End::Refused => {}
            End::Failed(why) => self.problem = Some(why),
        }
    }
}

/// How a change of a label ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Done,
    /// The user did not agree to delete it.
    Refused,
    Failed(String),
}

/// The title and the text of the question before a label is deleted.
pub fn question_before_deleting(label: &LabelName, workspaces: u64) -> (String, String) {
    let many = if workspaces == 1 { "" } else { "s" };
    (
        format!("Delete {}?", label.as_str()),
        format!("This removes the label from {workspaces} workspace{many} on this host."),
    )
}

/// Written after the tests of Paseo's `workspace-labels`.
#[cfg(test)]
mod tests {
    use paseo_protocol::{WorkspaceLabelColor, WorkspaceLabelDefinition};

    use super::*;
    use crate::labels::Access;

    fn catalog(names: &[&str]) -> Catalog {
        let label = |name: &&str| WorkspaceLabelDefinition {
            name: (*name).into(),
            color: WorkspaceLabelColor::Red,
        };
        let all: Vec<_> = names.iter().map(label).collect();
        Catalog::new(&all, Access::Online { has_failed: false })
    }

    fn name(text: &str) -> LabelName {
        LabelName::new(text).unwrap()
    }

    fn editing(catalog: &Catalog) -> Managing {
        let mut own = Managing::default();
        own.edit(&catalog.all()[0]);
        own
    }

    #[test]
    fn a_change_has_only_what_is_different() {
        let catalog = catalog(&["Urgent"]);
        let mut own = editing(&catalog);
        assert_eq!(own.save(&catalog), None);
        for same in ["", "  ", " Urgent "] {
            own.write_name(same);
            assert_eq!(own.change(&catalog), None, "{same:?}");
        }
        own.write_name("urgent  now");
        own.choose_color(LabelColor::Blue);
        let wanted = LabelChange {
            label: name("Urgent"),
            new_name: Some(name("urgent now")),
            new_color: Some(LabelColor::Blue),
        };
        assert_eq!(own.save(&catalog), Some(wanted));
        assert_eq!(own.save(&catalog), None, "one after the other");
        own.settle(End::Done);
        assert_eq!(own.draft(), None);
    }

    #[test]
    fn a_failure_keeps_what_is_written() {
        let catalog = catalog(&["Urgent"]);
        let mut own = editing(&catalog);
        own.write_name("Later");
        assert!(own.save(&catalog).is_some());
        own.go_back();
        assert!(own.draft().is_some(), "it waits for the daemon");
        own.settle(End::Failed("There is one already".into()));
        assert_eq!(own.draft().unwrap().name, "Later");
        assert_eq!(own.problem(), Some("There is one already"));
        own.go_back();
        assert_eq!(own, Managing::default());
    }

    #[test]
    fn a_label_is_deleted_only_if_the_user_agrees() {
        let catalog = catalog(&["Urgent"]);
        let mut own = editing(&catalog);
        assert_eq!(own.delete(&catalog), Some(name("Urgent")));
        own.settle(End::Refused);
        assert!(own.draft().is_some());
        assert_eq!(own.delete(&catalog), Some(name("Urgent")));
        own.settle(End::Done);
        assert_eq!(own.draft(), None);
        let (title, text) = question_before_deleting(&name("Urgent"), 1);
        assert_eq!(title, "Delete Urgent?");
        assert_eq!(
            text,
            "This removes the label from 1 workspace on this host."
        );
    }

    #[test]
    fn a_search_finds_a_part_of_a_name() {
        let catalog = catalog(&["Urgent", "bug", "Needs review"]);
        let mut own = Managing::default();
        own.search(" UR ");
        assert_eq!(own.labels(&catalog), [&catalog.all()[0]]);
        own.search("");
        assert_eq!(own.labels(&catalog).len(), 3);
    }

    #[test]
    fn nothing_changes_a_label_that_is_gone() {
        let all = catalog(&["Urgent"]);
        let mut own = editing(&all);
        own.write_name("Later");
        assert_eq!(own.save(&catalog(&[])), None);
        assert_eq!(own.delete(&catalog(&[])), None);
    }
}
