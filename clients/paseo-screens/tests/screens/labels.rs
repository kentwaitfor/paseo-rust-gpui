//! The labels of a workspace.

use paseo_protocol::{WorkspaceLabelColor, WorkspaceLabelDefinition};
use paseo_screens::{Answer, LabelsWorkspaces};
use paseo_workspaces::{Assignment, Label, LabelName};
use paseo_workspaces_view::{names as list};

use super::{agents, App, Asked, WIDE};

impl LabelsWorkspaces for Asked {
    fn label_workspace(&self, workspace: &str, own: &Assignment) -> Answer<()> {
        let what = if own.is_assigned { "label" } else { "unlabel" };
        let Label { name, color } = &own.label;
        let label = format!("{} {}", name.as_str(), color.label());
        self.note(format!("{what} {workspace}: {label}"));
        self.answer(())
    }
}

impl App {
    fn follow_labels(&mut self, all: &[WorkspaceLabelDefinition]) {
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_labels(all, false, window, cx);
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
