//! What there is in place of a workspace that the daemon does not list.

use std::collections::BTreeMap;

use paseo_archive::{Restorable, Verdict};
use paseo_command_center_contents::Can;
use paseo_screens::{Answer, KnowsArchived, Told, names as own};
use paseo_ui::names::{self as shell, Name};
use paseo_workspaces::Subject;
use paseo_workspaces_view::names as list;
use paseo_workspaces_view::new_workspace::names as fields;

use super::center::with;
use crate::changing::key;
use crate::{App, Asked, Status, agents, directory_with, row};

/// What the daemon says of workspaces that it does not list, by their ids.
#[derive(Default)]
pub(crate) struct Archive {
    pub(crate) times: BTreeMap<String, i64>,
    pub(crate) verdicts: BTreeMap<String, Verdict>,
}

impl KnowsArchived for Asked {
    fn look_up_archived(&self, workspace: &str) -> Answer<Option<i64>> {
        self.note(format!("look up {workspace}"));
        self.answer(self.archive.borrow().times.get(workspace).copied())
    }

    fn inspect_archived(&self, workspace: &str) -> Answer<Verdict> {
        self.note(format!("inspect the archived {workspace}"));
        let known = self.archive.borrow().verdicts.get(workspace).cloned();
        self.answer(known.unwrap_or(Verdict::Unknown))
    }
}

fn restorable(branch: Option<&str>) -> Verdict {
    Verdict::Restorable(Restorable {
        name: "Old one".into(),
        branch: branch.map(Into::into),
    })
}

impl App {
    fn list_only(&mut self, ids: &[&str]) {
        self.follow(Told {
            host: Some("host".into()),
            is_connected: true,
            archive: Can::of(|_| true),
            directory: directory_with(agents(), ids),
            ..Told::default()
        });
    }

    fn keep(&self, workspace: &str, verdict: Verdict) {
        let mut archive = self.asked.archive.borrow_mut();
        archive.times.insert(workspace.into(), 0);
        archive.verdicts.insert(workspace.into(), verdict);
    }

    /// Chooses the archived workspace "old" in the command center.
    fn open_old(verdict: Verdict) -> Self {
        let mut app = Self::with_archive();
        app.keep("old", verdict);
        app.driver.click(&row("one"));
        with(&mut app.driver, "y");
        app.settle();
        app.asked.take();
        app.driver
            .click(&Name::of("command-center-workspace", key("old")));
        app.settle();
        app
    }

    fn told_of(&self, start: &str) -> Vec<String> {
        let mut told = self.asked.take();
        told.retain(|told| told.starts_with(start));
        told
    }

    fn label_there(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }
}

#[test]
fn an_archived_workspace_that_is_chosen_opens_and_comes_back_with_enter() {
    let mut app = App::open_old(restorable(Some("topic")));
    let told = app.asked.take();
    let look = told.iter().position(|told| told == "look up old");
    let inspect = told
        .iter()
        .position(|told| told == "inspect the archived old");
    assert!(look.is_some() && look < inspect, "{told:?}");
    assert!(!app.is_open());
    assert!(app.is_there(&own::AWAY_NAME));
    assert!(app.is_there(&own::AWAY_TIME));
    assert!(app.is_there(&own::AWAY_BRANCH));
    assert!(!app.is_there(&list::HEADER_TITLE));
    assert!(!app.is_there(&list::HEADER_LOADING));
    assert_eq!(
        app.label_there(&own::UNARCHIVE_WORKSPACE).as_deref(),
        Some("Unarchive")
    );

    // The sidebar has the focus still.
    app.driver.press("enter");
    let label = app.label_there(&own::UNARCHIVE_WORKSPACE);
    assert_eq!(label.as_deref(), Some("Unarchiving..."));
    app.settle();
    assert_eq!(app.told_of("restore"), ["restore old"]);

    app.list_only(&["one", "two", "old"]);
    app.settle();
    assert!(!app.is_there(&own::AWAY));
    assert!(app.is_there(&list::HEADER_TITLE));
}

#[test]
fn enter_is_for_what_has_the_focus_after_tab() {
    let mut app = App::open_old(restorable(None));
    app.driver.press("shift-enter");
    app.driver.press("tab");
    app.driver.press("enter");
    app.driver.wait(std::time::Duration::from_secs(1));
    assert!(app.told_of("restore").is_empty());
}

#[test]
fn one_that_can_not_come_back_says_why() {
    let mut app = App::open_old(Verdict::Impossible("Its folder is gone".into()));
    assert!(app.is_there(&own::AWAY_REASON));
    assert!(!app.is_there(&own::UNARCHIVE_WORKSPACE));
    app.driver.click(&own::AWAY_BACK);
    app.settle();
    assert!(!app.is_there(&own::AWAY));
    assert!(app.is_there(&list::HEADER_TITLE), "it was open before");
}

#[test]
fn what_failed_can_be_tried_again() {
    let mut app = App::with_archive();
    app.driver.click(&row("two"));
    app.keep("two", restorable(None));
    app.asked.is_broken.set(true);
    app.list_only(&["one"]);
    app.settle();
    assert!(app.is_there(&own::AWAY_PROBLEM));
    app.asked.is_broken.set(false);
    app.driver.click(&own::AWAY_RETRY);
    app.settle();
    assert!(!app.is_there(&own::AWAY_PROBLEM));
    assert!(!app.is_there(&own::AWAY_BRANCH));

    app.asked.is_broken.set(true);
    app.driver.click(&own::UNARCHIVE_WORKSPACE);
    app.driver.wait(std::time::Duration::from_secs(1));
    assert!(app.is_there(&own::AWAY_PROBLEM));
    assert_eq!(
        app.label_there(&own::UNARCHIVE_WORKSPACE).as_deref(),
        Some("Retry")
    );
}

/// Somebody else archived it while it was open here.
#[test]
fn a_workspace_that_goes_while_it_is_open_leaves_its_page() {
    let mut app = App::with_archive();
    app.keep("one", restorable(None));
    app.driver.click(&row("one"));
    app.driver.click(&list::tab(&Subject::Agent("a".into())));
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.asked.take();
    app.list_only(&["two"]);
    app.settle();
    assert!(app.is_there(&own::AWAY_NAME));
    assert!(!app.is_there(&shell::EXPLORER_TOGGLE));
    assert!(!app.is_there(&list::tab(&Subject::Agent("a".into()))));
    assert!(!app.is_there(&fields::PROJECT));

    // It comes back somewhere else, and nothing waits then.
    app.list_only(&["one", "two"]);
    assert!(!app.is_there(&own::AWAY));
    assert!(app.is_there(&list::tab(&Subject::Agent("a".into()))));
    assert_eq!(
        app.label_there(&shell::EXPLORER_TOGGLE).as_deref(),
        Some("Close Explorer sidebar"),
        "it is as it was left"
    );
}

#[test]
fn a_workspace_that_nobody_knows_is_missing() {
    let mut app = App::with_archive();
    app.driver.click(&row("one"));
    app.asked.take();
    app.list_only(&["two"]);
    app.settle();
    assert!(app.is_there(&own::AWAY_REASON));
    let told = app.asked.take();
    assert!(told.contains(&"look up one".into()), "{told:?}");
    assert!(!told.iter().any(|told| told.starts_with("inspect")));
}

/// What there is of it shows only when its chat is loaded, or after some time.
#[test]
fn the_page_stays_until_the_chat_is_there() {
    let bring_back = || {
        let mut app = App::with_archive();
        app.keep("one", restorable(None));
        app.driver.click(&row("one"));
        app.list_only(&["two"]);
        app.settle();
        app.driver.press("enter");
        app.driver.wait(std::time::Duration::from_secs(1));
        app.list_only(&["one", "two"]);
        assert!(app.is_there(&own::AWAY));
        app
    };
    let mut app = bring_back();
    app.load("a", Status::Ready, true);
    app.settle();
    assert!(!app.is_there(&own::AWAY));

    let mut app = bring_back();
    app.driver.wait(std::time::Duration::from_secs(3));
    assert!(!app.is_there(&own::AWAY));
}
