//! Archiving workspaces, and taking it back.

use gpui::{Bounds, Pixels, px};
use paseo_client::Failure;
use paseo_client::directory::{Shown, Workspaces};
use paseo_client::workspaces::Archived;
use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceArchiveWarning};
use paseo_screens::{Answer, ArchivesWorkspaces, Told, names};
use paseo_ui::names as shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::{question, toast};
use paseo_workspaces::Abilities as WorkspaceAbilities;
use paseo_workspaces_view::names as list;
use serde_json::json;
use std::collections::BTreeMap;
use std::task::Waker;
use std::time::Duration;

use super::{App, Asked, WIDE, agents, directory, from, row};

const COMMAND_Z: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-z",
    Keyboard::Other => "ctrl-z",
};

const SIDEBAR: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-b",
    Keyboard::Other => "ctrl-b",
};

pub(super) const ARCHIVE: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-shift-backspace",
    Keyboard::Other => "ctrl-shift-backspace",
};

impl ArchivesWorkspaces for Asked {
    fn inspect_archive(
        &self,
        workspaces: Vec<String>,
    ) -> Answer<BTreeMap<String, Vec<WorkspaceArchiveWarning>>> {
        self.note(format!("inspect {}", workspaces.join(" ")));
        let Some(losses) = self.losses.borrow().clone() else {
            return Box::pin(std::future::pending());
        };
        let waits = match workspaces.as_slice() {
            [one] if one == "one" => self.inspects_later.clone(),
            _ => Default::default(),
        };
        let all = workspaces.into_iter().map(|id| (id, losses.clone()));
        let answer = self.answer(all.collect());
        Box::pin(async move {
            super::until_taken(waits).await;
            answer.await
        })
    }

    fn archive_workspace(&self, workspace: &str, force: bool) -> Answer<Archived> {
        let how = if force { " with all in it" } else { "" };
        self.note(format!("archive {workspace}{how}"));
        if self.failures.borrow().contains(workspace) {
            let why = Failure::TimedOut("It took too long".into());
            return Box::pin(std::future::ready(Err(why)));
        }
        let done = self.archives.borrow_mut().pop_front();
        self.answer(done.unwrap_or(Archived::Done { left_behind: None }))
    }

    fn undo_archive(&self, workspace: &str, before: Box<CreationSnapshotWorkspace>) -> Answer<()> {
        assert_eq!(before.id, workspace);
        self.note(format!("undo {workspace}"));
        self.answer(())
    }
}

pub(super) fn loss(message: &str) -> WorkspaceArchiveWarning {
    from(json!({ "message": message }))
}

/// As the list is once a workspace is archived.
fn without(workspace: &str) -> Shown {
    let mut shown = directory(agents());
    let all = std::mem::take(&mut shown.workspaces);
    let left = all.iter().filter(|own| own.id != workspace).cloned();
    shown.workspaces = Workspaces::new(all.projects().cloned(), left);
    shown
}

impl App {
    pub(super) fn open_to_archive(losses: &[WorkspaceArchiveWarning]) -> Self {
        let mut app = Self::open(WIDE);
        app.asked.losses.replace(Some(losses.to_vec()));
        app.tell_able(agents());
        app.driver.click(&row("one"));
        app.asked.take();
        app
    }

    /// The message in the sidebar.
    pub(super) fn message(&mut self) -> Option<String> {
        let kinds = [toast::TOAST, names::WORKSPACE_ARCHIVED];
        kinds.iter().find_map(|name| self.driver.heard(name)?.label)
    }

    pub(super) fn archived(&self) -> Vec<String> {
        let mut asked = self.asked.take();
        asked.retain(|one| {
            let starts = ["inspect", "archive", "undo"];
            starts.iter().any(|start| one.starts_with(start))
        });
        asked
    }
}

#[test]
fn a_workspace_with_nothing_to_lose_is_archived_at_once_and_comes_back() {
    let mut app = App::open_to_archive(&[]);
    app.choose("two", "archive");
    assert_eq!(app.archived(), ["inspect two", "archive two"]);
    assert!(!app.is_there(&question::QUESTION));
    app.tell_all_of(without("two"));
    app.settle();
    assert_eq!(app.message().as_deref(), Some("Workspace archived"));
    app.driver.click(&names::UNDO_WORKSPACE_ARCHIVE);
    assert_eq!(app.archived(), ["undo two"]);
    app.settle();
    assert!(!app.is_there(&names::WORKSPACE_ARCHIVED));

    // There is nothing more to take back.
    app.driver.press(COMMAND_Z);
    assert!(app.archived().is_empty());
}

#[test]
fn the_keys_archive_the_open_workspace_and_take_back_the_last_one() {
    let mut app = App::open_to_archive(&[]);
    app.driver.press(ARCHIVE);
    app.settle();
    assert_eq!(app.archived(), ["inspect one", "archive one"]);
    app.tell_all_of(without("one"));
    app.choose("two", "archive");
    assert_eq!(app.archived(), ["inspect two", "archive two"]);
    app.driver.press(COMMAND_Z);
    app.settle();
    assert_eq!(app.archived(), ["undo two"]);

    // The other one is not offered any more.
    app.driver.press(COMMAND_Z);
    assert!(app.archived().is_empty());
}

#[test]
fn the_offer_to_take_it_back_ends() {
    let mut app = App::open_to_archive(&[]);
    app.choose("two", "archive");
    app.archived();
    app.driver.wait(Duration::from_secs(7));
    app.settle();
    assert!(!app.is_there(&names::WORKSPACE_ARCHIVED));
    app.driver.press(COMMAND_Z);
    assert!(app.archived().is_empty());
}

#[test]
fn what_would_be_lost_is_asked_about() {
    let mut app = App::open_to_archive(&[loss("Work is lost")]);
    app.choose("two", "archive");
    assert!(app.is_there(&question::QUESTION));
    app.driver.click(&question::NO);
    app.settle();
    assert_eq!(app.archived(), ["inspect two"]);

    // It changed since the daemon looked.
    let blocked = Archived::Blocked(vec![loss("More is lost")]);
    app.asked.archives.borrow_mut().push_back(blocked);
    app.choose("two", "archive");
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(
        app.archived(),
        ["inspect two", "archive two with all in it"]
    );
    assert!(app.is_there(&question::QUESTION));
    assert!(!app.is_there(&names::WORKSPACE_ARCHIVED));
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(app.archived(), ["archive two with all in it"]);
    assert_eq!(app.message().as_deref(), Some("Workspace archived"));
}

#[test]
fn a_daemon_that_looks_for_long_is_waited_for() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    app.asked.take();
    app.choose("two", "archive");
    assert_eq!(app.archived(), ["inspect two"]);
    assert!(app.is_there(&list::ARCHIVING));
    app.driver.click(&row("one"));
    app.driver.press(ARCHIVE);
    app.driver.press(ARCHIVE);
    assert_eq!(app.archived(), ["inspect one"], "once is enough");
}

impl App {
    /// "one" is open, and the daemon has not yet said what its archive would lose.
    fn open_while_inspected() -> Self {
        let mut app = Self::open_to_archive(&[]);
        let waits = Some(Waker::noop().clone());
        app.asked.inspects_later.replace(waits);
        app.driver.press(ARCHIVE);
        assert_eq!(app.archived(), ["inspect one"]);
        app
    }

    fn inspected(&mut self) {
        let waker = self.asked.inspects_later.take().expect("it waits");
        waker.wake();
        self.settle();
    }
}

#[test]
fn a_workspace_that_was_opened_meanwhile_stays_open() {
    let mut app = App::open_while_inspected();
    app.driver.click(&row("two"));
    app.inspected();
    assert_eq!(app.archived(), ["archive one"]);
    app.tell_all_of(without("one"));
    app.settle();
    assert!(app.is_there(&super::agent_tab("c")));
}

#[test]
fn another_workspace_can_be_archived_meanwhile() {
    let mut app = App::open_while_inspected();
    app.driver.click(&row("two"));
    app.driver.press(ARCHIVE);
    assert_eq!(app.archived(), ["inspect two", "archive two"]);
    app.inspected();
    assert_eq!(app.archived(), ["archive one"]);
}

#[test]
fn an_archive_that_fails_or_leaves_a_folder_says_so() {
    let mut app = App::open_to_archive(&[]);
    app.asked.is_broken.set(true);
    app.choose("two", "archive");
    assert_eq!(app.message().as_deref(), Some("It took too long"));
    app.asked.is_broken.set(false);
    let left_behind = Some("/src/two".into());
    let done = Archived::Done { left_behind };
    app.asked.archives.borrow_mut().push_back(done);
    app.archived();
    app.choose("two", "archive");
    let text = "Workspace archived. Its folder is still on disk: /src/two";
    assert_eq!(app.message().as_deref(), Some(text));
    app.driver.click(&names::UNDO_WORKSPACE_ARCHIVE);
    assert_eq!(app.archived(), ["inspect two", "archive two", "undo two"]);
}

#[test]
fn nothing_is_archived_while_the_daemon_is_away() {
    let mut app = App::open_to_archive(&[]);
    app.follow(Told {
        host: Some("host".into()),
        workspaces: WorkspaceAbilities {
            archives: true,
            ..WorkspaceAbilities::default()
        },
        directory: directory(agents()),
        ..Told::default()
    });
    app.asked.take();
    app.driver.press(ARCHIVE);
    app.settle();
    assert!(app.archived().is_empty());
    assert_eq!(app.message().as_deref(), Some("Host is not connected"));
}

/// The message and its button, after "two" was archived with the keys.
fn places(app: &mut App) -> [Bounds<Pixels>; 2] {
    app.driver.click(&row("two"));
    app.driver.press(ARCHIVE);
    app.settle();
    let names = [names::WORKSPACE_ARCHIVED, names::UNDO_WORKSPACE_ARCHIVE];
    names.map(|name| app.driver.find(&name).expect("the message"))
}

#[test]
fn the_message_is_above_the_end_of_the_sidebar_and_holds_its_button() {
    for narrower in [0, -400] {
        let mut app = App::open_to_archive(&[]);
        app.driver.drag(&shell::SIDEBAR_RESIZE_HANDLE, narrower);
        let [message, undo] = places(&mut app);
        let footer = app.driver.find(&shell::SIDEBAR_FOOTER).expect("the end");
        assert!(message.left() >= footer.left() && message.right() <= footer.right());
        let gap = footer.top() - message.bottom();
        assert!(gap >= px(0.) && gap <= px(16.), "{gap:?}");
        assert!(undo.right() <= message.right() && undo.bottom() <= message.bottom());
        assert!(undo.left() >= message.left() && undo.top() >= message.top());
    }
}

#[test]
fn without_a_sidebar_the_message_is_at_the_top_of_the_window() {
    let mut app = App::open_to_archive(&[]);
    app.driver.click(&row("two"));
    app.driver.press(SIDEBAR);
    app.settle();
    assert!(!app.is_there(&row("two")));
    app.driver.press(ARCHIVE);
    app.settle();
    let message = app.driver.find(&names::WORKSPACE_ARCHIVED);
    assert!(message.expect("the message").top() < WIDE.height / 2.);
}

#[test]
fn the_mouse_on_the_message_leaves_more_time_to_take_it_back() {
    let mut app = App::open_to_archive(&[]);
    places(&mut app);
    app.archived();
    app.driver.hover(&names::UNDO_WORKSPACE_ARCHIVE);
    app.driver.wait(Duration::from_secs(20));
    app.settle();
    assert!(app.is_there(&names::UNDO_WORKSPACE_ARCHIVE));
    app.look_away();
    app.driver.wait(Duration::from_secs(7));
    app.settle();
    assert!(!app.is_there(&names::UNDO_WORKSPACE_ARCHIVE));
    app.driver.press(COMMAND_Z);
    assert!(app.archived().is_empty());
}
