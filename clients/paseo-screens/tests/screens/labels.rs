//! The labels of a workspace.

use paseo_protocol::{WorkspaceLabelColor, WorkspaceLabelDefinition};
use paseo_screens::{Answer, LabelsWorkspaces};
use paseo_ui::{names as shell, question};
use paseo_workspaces::{Assignment, Label, LabelChange, LabelColor, LabelName};
use paseo_workspaces_view::names as list;

use super::{App, Asked, WIDE, agents, host};

impl LabelsWorkspaces for Asked {
    fn label_workspace(&self, workspace: &str, own: &Assignment) -> Answer<()> {
        let what = if own.is_assigned { "label" } else { "unlabel" };
        let Label { name, color } = &own.label;
        let label = format!("{} {}", name.as_str(), color.label());
        self.note(format!("{what} {workspace}: {label}"));
        self.answer(())
    }

    fn update_label(&self, change: &LabelChange) -> Answer<()> {
        let name = change.new_name.as_ref().map(LabelName::as_str);
        let color = change.new_color.map(LabelColor::label);
        self.note(format!(
            "change {}: {name:?} {color:?}",
            change.label.as_str()
        ));
        self.answer(())
    }

    fn delete_label(&self, label: &LabelName) -> Answer<()> {
        self.note(format!("delete label {}", label.as_str()));
        self.answer(())
    }

    fn count_labelled(&self, label: &LabelName) -> Answer<u64> {
        self.note(format!("count {}", label.as_str()));
        self.answer(2)
    }
}

impl App {
    pub(super) fn follow_labels(&mut self, all: &[WorkspaceLabelDefinition]) {
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_labels(&host(), all, false, window, cx);
            });
        });
        self.settle();
    }
}

#[test]
fn a_label_is_made_for_a_workspace_and_taken_away() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    let red = |name: &str| WorkspaceLabelDefinition {
        name: name.into(),
        color: WorkspaceLabelColor::Red,
    };
    app.follow_labels(&[red("Urgent")]);
    app.asked.take();
    let urgent = list::label_choice(&LabelName::new("Urgent").unwrap());
    app.choose("two", "labels");
    app.driver.click(&urgent);
    app.settle();
    assert_eq!(app.asked.take(), ["label two: Urgent Red"]);

    app.driver.click(&list::CREATE_LABEL);
    app.settle();
    app.driver.type_text("Later");
    app.asked.is_broken.set(true);
    app.driver.click(&list::SUBMIT_LABEL);
    app.settle();
    assert_eq!(app.asked.take(), ["label two: Later Violet"]);
    let problem = app.driver.heard(&list::LABEL_PROBLEM).unwrap();
    assert_eq!(problem.label.as_deref(), Some("It took too long"));

    app.asked.is_broken.set(false);
    app.driver.click(&list::SUBMIT_LABEL);
    app.settle();
    assert_eq!(app.asked.take(), ["label two: Later Violet"]);
    assert!(!app.is_there(&list::NEW_LABEL));
    assert!(app.is_there(&urgent));
}

/// Opens the sheet from the menu of the list's top, and in it the page of the label "Urgent".
fn edit_urgent(app: &mut App) {
    app.driver.click(&shell::SIDEBAR_DISPLAY);
    app.settle();
    app.driver.click(&list::DISPLAY_LABELS);
    app.settle();
    app.driver.click(&list::MANAGE_LABELS);
    app.settle();
    let edit = list::edit_label(&LabelName::new("Urgent").unwrap());
    app.driver.hover(&edit);
    app.settle();
    app.driver.click(&edit);
    app.settle();
}

#[test]
fn a_label_is_changed_and_deleted_for_all_workspaces() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    let red = |name: &str| WorkspaceLabelDefinition {
        name: name.into(),
        color: WorkspaceLabelColor::Red,
    };
    app.follow_labels(&[red("Urgent")]);
    edit_urgent(&mut app);
    app.asked.take();
    app.driver.click(&list::label_swatch(LabelColor::Teal));
    app.asked.is_broken.set(true);
    app.driver.click(&list::MANAGER_SAVE);
    app.settle();
    assert_eq!(app.asked.take(), [r#"change Urgent: None Some("Teal")"#]);
    let problem = app.driver.heard(&list::MANAGER_PROBLEM).unwrap();
    assert_eq!(problem.label.as_deref(), Some("It took too long"));

    app.driver.click(&list::MANAGER_DELETE);
    app.settle();
    assert_eq!(app.asked.take(), ["count Urgent"]);
    assert!(!app.is_there(&question::QUESTION), "nobody knows how many");

    app.asked.is_broken.set(false);
    app.driver.click(&list::MANAGER_DELETE);
    app.settle();
    let asked = app.driver.heard(&question::QUESTION).unwrap().label;
    assert_eq!(asked.as_deref(), Some("Delete Urgent?"));
    app.driver.click(&question::NO);
    app.settle();
    assert_eq!(app.asked.take(), ["count Urgent"]);
    assert!(app.is_there(&list::MANAGER_DELETE), "it is still open");

    app.driver.click(&list::MANAGER_DELETE);
    app.settle();
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(app.asked.take(), ["count Urgent", "delete label Urgent"]);
    assert!(!app.is_there(&list::MANAGER_DELETE));
    assert!(app.is_there(&list::MANAGER));
}
