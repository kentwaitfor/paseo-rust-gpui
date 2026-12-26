//! Choosing the host for a new workspace and for a new project. Both hosts have the same project.

use paseo_screens::Reach;
use paseo_ui::names as shell;
use paseo_workspaces_view::names as list;
use paseo_workspaces_view::new_workspace::names as fields;

use super::hosts::SECOND;
use super::new_workspace::{fork_to_page, open_page, said_before, told};
use super::*;

const FIRST: &str = "host";

impl App {
    /// The second host is there too, and everything goes on for the first one.
    fn meet_second(&mut self) {
        self.add_second();
        self.tell_as(SECOND, told());
    }

    pub(crate) fn tell_as(&mut self, host: &str, told: Told) {
        let first = std::mem::replace(&mut self.host, HostId(host.into()));
        self.follow(Told {
            host: told.host.map(|_| host.into()),
            ..told
        });
        self.host = first;
    }

    /// The host that a workspace is made on now.
    fn made_on(&mut self) -> Option<HostId> {
        self.driver.click(&composer::CREATE);
        self.make("three");
        self.open_host()
    }

    fn open_host(&mut self) -> Option<HostId> {
        let screens = self.screens.clone();
        self.driver.update(|_, cx| screens.read(cx).open_host())
    }
}

fn away() -> Told {
    Told {
        host: None,
        is_connected: false,
        reach: Reach::Offline,
        ..Told::default()
    }
}

#[test]
fn a_workspace_is_made_on_the_chosen_host() {
    for (choice, host) in [(None, FIRST), (Some(SECOND), SECOND)] {
        let mut app = open_page(WIDE);
        app.meet_second();
        app.driver.type_text("Go");
        if let Some(choice) = choice {
            app.pick(&fields::HOST, &fields::host(choice));
        }
        assert_eq!(app.written(), "Go");
        app.driver.press("backspace backspace");
        assert_eq!(app.made_on(), Some(HostId(host.into())));
    }
}

#[test]
fn a_picture_goes_to_the_host_that_is_chosen_later() {
    let files = Files::new("later-host", &["a.png"]);
    let mut app = open_page(WIDE);
    app.meet_second();
    app.driver.click(&composer::ATTACH);
    app.driver.click(&composer::ADD_PICTURE);
    app.driver.choose_files(files.paths(&["a.png"]));
    app.pick(&fields::HOST, &fields::host(SECOND));
    app.host = HostId(SECOND.into());
    app.provide();
    assert!(app.is_there(&composer::TRAY));
    app.pick_first_model();
    app.driver.type_text("Look");
    app.driver.press("enter");
    let pictures = app.first_pictures();
    assert_eq!(pictures.len(), 1);
    assert!(pictures[0] > 0, "it is not on any host yet");
    app.make("three");
    assert_eq!(app.open_host(), Some(HostId(SECOND.into())));
}

#[test]
fn a_fork_takes_what_was_said_to_another_host() {
    let mut app = fork_to_page(&Rc::default());
    app.meet_second();
    app.pick(&fields::HOST, &fields::host(SECOND));
    app.host = HostId(SECOND.into());
    app.provide();
    app.driver.type_text("Go on");
    app.driver.press("enter");
    let said = said_before(&app);
    assert!(app.is_there(&said));
    assert_eq!(app.first_agent(), (Some("large".into()), 1));
    app.make("three");
    assert_eq!(app.open_host(), Some(HostId(SECOND.into())));
}

#[test]
fn a_picked_branch_stays_on_another_host() {
    let mut app = open_page(WIDE);
    app.meet_second();
    app.pick(&fields::PLACE, &fields::NEW_WORKTREE);
    app.pick(&fields::BASE, &fields::branch("other"));
    app.pick(&fields::HOST, &fields::host(SECOND));
    app.driver.click(&composer::CREATE);
    let source = app.source().to_string();
    assert!(source.contains("other"), "{source}");
}

#[test]
fn the_page_is_there_before_any_host_is() {
    let mut app = App::open(WIDE);
    app.add_second();
    app.tell_as(FIRST, away());
    assert!(app.is_there(&names::NEW_WORKSPACE));
    app.driver.click(&composer::CREATE);
    assert!(!app.asked.page.was_ordered());
    // As in Paseo, it stays with the first one that is kept, also if another one comes first.
    app.meet_second();
    app.tell_as(FIRST, told());
    assert_eq!(app.made_on(), Some(HostId(FIRST.into())));
}

#[test]
fn a_new_workspace_is_for_the_host_of_the_open_one() {
    let mut app = open_page(WIDE);
    app.meet_second();
    app.driver.click(&list::row(&WorkspaceKey {
        host: HostId(SECOND.into()),
        id: "one".into(),
    }));
    app.look_away();
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert_eq!(app.made_on(), Some(HostId(SECOND.into())));
}

#[test]
fn a_project_is_added_to_the_chosen_host() {
    let mut app = open_page(WIDE);
    app.driver.click(&shell::SIDEBAR_ADD_PROJECT);
    app.settle();
    assert!(!app.is_there(&list::ADDING_HOST), "there is only one");
    app.driver.press("escape");
    app.settle();

    app.meet_second();
    app.driver.click(&shell::SIDEBAR_ADD_PROJECT);
    app.settle();
    app.driver.click(&list::ADDING_HOST);
    app.settle();
    app.driver.click(&list::adding_host(SECOND));
    app.settle();
    // Escape closes the list before the sheet.
    app.driver.click(&list::ADDING_HOST);
    app.settle();
    app.driver.press("escape");
    app.settle();
    assert!(!app.is_there(&list::adding_host(SECOND)));
    assert!(app.is_there(&list::ADDING));
    app.add_beta();
    assert!(!app.is_there(&list::ADDING));
    assert_eq!(app.made_on(), Some(HostId(SECOND.into())));
}

#[test]
fn the_page_adds_a_project_to_its_own_host() {
    let mut app = open_page(WIDE);
    app.meet_second();
    app.pick(&fields::HOST, &fields::host(SECOND));
    app.pick(&fields::PROJECT, &fields::ADD_PROJECT);
    app.add_beta();
    assert_eq!(app.made_on(), Some(HostId(SECOND.into())));
}
