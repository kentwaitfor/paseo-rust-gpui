//! The setup of a worktree.

use std::time::Duration;

use gpui::Task;
use paseo_client::directory::Workspaces;
use paseo_screens::{Answer, FromSetup, Hear, PreparesWorktrees, SetupAbilities, Started, Told};
use paseo_ui::names::Name;
use paseo_workspaces::Subject;
use paseo_workspaces::worktree_setup::{Status, WorktreeSetup};
use paseo_workspaces_view::names as list;
use serde_json::json;

use super::{App, Asked, WIDE, agent, from, listen, row, tell};

impl PreparesWorktrees for Asked {
    fn observe_setup(
        &self,
        workspace: &str,
        hear: Hear<FromSetup>,
        cx: &mut gpui::App,
    ) -> Task<()> {
        self.note(format!("observe {workspace}"));
        listen(&self.setups, workspace.into(), hear, cx)
    }

    fn has_setup(&self, _: &str) -> Answer<Option<bool>> {
        self.setups_read.set(self.setups_read.get() + 1);
        self.answer(self.setup.get())
    }

    fn run_setup(&self, workspace: &str) -> Started {
        self.note(format!("run {workspace}"));
        let refused = self.refuses.borrow().clone();
        Box::pin(async move { refused.map_or(Ok(()), Err) })
    }
}

/// The setup of workspace "one" went like this.
fn told(status: Option<&str>) -> Told {
    let mut told = App::told(vec![agent("a", "one", &json!({}))], true);
    told.setups = SetupAbilities {
        observes: true,
        runs: true,
    };
    let all = std::mem::take(&mut told.directory.workspaces);
    let own = all.iter().cloned().map(|mut own| {
        if own.id == "one" {
            own.setup_status = Some(status.map(|status| from(json!(status))));
        }
        own
    });
    told.directory.workspaces = Workspaces::new(all.projects().cloned(), own);
    told
}

fn tab() -> Name {
    list::tab(&Subject::Setup("one".into()))
}

fn close() -> Name {
    list::close_tab(&Subject::Setup("one".into()))
}

fn opened(status: Option<&str>) -> App {
    let mut app = App::open(WIDE);
    app.follow(told(status));
    app.driver.click(&row("one"));
    app
}

impl App {
    fn of_setups(&self) -> Vec<String> {
        let mut told = self.asked.take();
        told.retain(|told| told.starts_with("observe") || told.starts_with("run"));
        told
    }

    fn is_observed(&self) -> bool {
        self.asked.setups.borrow().contains_key("one")
    }

    fn tell_setup(&mut self, said: FromSetup) {
        let setups = self.asked.setups.clone();
        self.driver.update(|_, cx| tell(&setups, "one", said, cx));
        self.driver.wait(Duration::ZERO);
    }
}

fn blocked() -> FromSetup {
    Ok(Some(WorktreeSetup {
        status: Status::Blocked,
        commands: vec![],
        problem: None,
        repository: Some("someone/else".into()),
    }))
}

#[test]
fn a_setup_that_failed_gets_a_tab_once() {
    let mut app = opened(Some("running"));
    assert!(!app.is_there(&tab()));
    app.follow(told(Some("failed")));
    assert!(app.is_there(&tab()));
    // It is behind the chat, so nobody has to know more of it.
    assert_eq!(app.of_setups(), [""; 0]);
    app.driver.click(&tab());
    assert_eq!(app.of_setups(), ["observe one"]);
    app.driver.hover(&tab());
    app.driver.click(&close());
    assert!(!app.is_there(&tab()) && !app.is_observed());
    app.follow(told(Some("failed")));
    assert!(!app.is_there(&tab()), "the user closed it");
    app.follow(told(Some("completed")));
    app.follow(told(Some("blocked")));
    assert!(app.is_there(&tab()), "it is another one");
}

#[test]
fn a_setup_is_followed_while_somebody_sees_it() {
    let mut app = opened(Some("completed"));
    app.driver.click(&list::HEADER_MENU_BUTTON);
    app.driver.click(&list::SHOW_SETUP);
    app.driver.wait(Duration::ZERO);
    assert!(app.is_there(&list::SETUP) && app.is_observed());
    app.driver.click(&list::tab(&Subject::Agent("a".into())));
    assert!(!app.is_there(&list::SETUP) && !app.is_observed());
    app.driver.click(&tab());
    assert!(app.is_observed());
}

#[test]
fn a_blocked_setup_can_run() {
    let mut app = opened(Some("blocked"));
    app.driver.click(&tab());
    app.tell_setup(blocked());
    assert!(app.is_there(&list::SETUP_BLOCKED));
    app.asked.refuses.replace(Some("No".into()));
    app.of_setups();
    // The card of the workspace goes when the mouse leaves its row.
    app.driver.hover(&list::SETUP_BLOCKED);
    app.settle();
    app.driver.click(&list::SETUP_RUN);
    app.driver.wait(Duration::ZERO);
    assert_eq!(app.of_setups(), ["run one"]);
    assert!(app.is_there(&list::SETUP_NOT_STARTED));
}

#[test]
fn the_menu_shows_a_setup_only_if_there_is_one() {
    let mut app = opened(None);
    app.driver.click(&list::HEADER_MENU_BUTTON);
    assert!(!app.is_there(&list::SHOW_SETUP));
    // This one can't say whether there is one.
    let mut old = told(None);
    old.setups = SetupAbilities::default();
    app.follow(old);
    app.driver.click(&list::SHOW_SETUP);
    app.driver.wait(Duration::ZERO);
    assert!(app.is_there(&tab()) && !app.is_observed());
}
