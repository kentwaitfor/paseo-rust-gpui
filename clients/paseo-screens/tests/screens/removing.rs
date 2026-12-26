//! Removing a project.

use paseo_client::workspaces::Removed;
use paseo_screens::{Answer, Removal, RemovesProjects};
use paseo_ui::question;
use paseo_workspaces::{HostId, ProjectHome};
use std::cell::RefCell;
use std::rc::Rc;

use super::{App, Asked, agents, workspace_archives::loss};

impl RemovesProjects for Asked {
    fn remove_project(&self, project: &str, force: bool) -> Answer<Removed> {
        let how = if force { " with all in it" } else { "" };
        self.note(format!("remove {project}{how}"));
        let done = self.removals.borrow_mut().pop_front();
        self.answer(done.unwrap_or(Removed::Done))
    }
}

fn project() -> ProjectHome {
    ProjectHome {
        host: HostId("host".into()),
        id: "repo".into(),
    }
}

impl App {
    /// As a page that offers it does. What came of it is in the list then.
    pub(super) fn remove(&mut self) -> Rc<RefCell<Vec<Removal>>> {
        let ended = Rc::new(RefCell::new(vec![]));
        let (screens, out) = (self.screens.clone(), ended.clone());
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                let then = move |removal, _: &mut _, _: &mut _| out.borrow_mut().push(removal);
                screens.remove_project(&project(), "repo", then, window, cx);
            });
        });
        self.settle();
        ended
    }

    pub(super) fn removed(&self) -> Vec<String> {
        let mut asked = self.asked.take();
        asked.retain(|one| one.starts_with("inspect") || one.starts_with("remove"));
        asked
    }
}

#[test]
fn a_project_is_removed_once_the_user_agrees() {
    let mut app = App::open_to_archive(&[]);
    let ended = app.remove();
    assert!(app.is_there(&question::QUESTION));
    let again = app.remove();
    assert_eq!(*again.borrow(), [Removal::Busy]);
    app.driver.click(&question::NO);
    app.settle();
    assert_eq!(*ended.borrow(), [Removal::Canceled]);
    assert_eq!(app.removed(), ["inspect one two"]);

    let ended = app.remove();
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(*ended.borrow(), [Removal::Removed]);
    assert_eq!(app.removed(), ["inspect one two", "remove repo"]);
}

#[test]
fn a_project_that_is_blocked_is_asked_about_again() {
    let mut app = App::open_to_archive(&[loss("Work is lost")]);
    let blocked = || Removed::Blocked(vec![("two".into(), vec![loss("More is lost")])]);
    app.asked
        .removals
        .borrow_mut()
        .extend([blocked(), blocked()]);
    let ended = app.remove();
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(
        app.removed(),
        ["inspect one two", "remove repo with all in it"]
    );
    assert!(app.is_there(&question::QUESTION));
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(app.removed(), ["remove repo with all in it"]);
    assert_eq!(*ended.borrow(), [Removal::Failed]);
    let text = "Failed to remove some workspaces";
    assert_eq!(app.message().as_deref(), Some(text));
}

#[test]
fn the_user_reads_why_a_project_stays() {
    let mut app = App::open_to_archive(&[]);
    app.asked.is_broken.set(true);
    assert_eq!(*app.remove().borrow(), [Removal::Failed]);
    assert_eq!(app.message().as_deref(), Some("It took too long"));

    // An older daemon can't do it. As in Paseo, the user is asked before.
    app.asked.is_broken.set(false);
    app.tell(agents());
    app.asked.take();
    let ended = app.remove();
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(*ended.borrow(), [Removal::Failed]);
    let text = "Update the host to remove projects.";
    assert_eq!(app.message().as_deref(), Some(text));
    assert!(app.removed().is_empty());
}
