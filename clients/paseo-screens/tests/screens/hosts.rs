//! Two hosts that use the same ids for their workspaces, agents and terminals, and have the same
//! folders.

use paseo_workspaces_view::new_workspace::names as form;

use super::*;

const FIRST: &str = "host";
pub(crate) const SECOND: &str = "other";

fn told_by(host: &str) -> Told {
    Told {
        host: Some(host.into()),
        ..App::told(agents(), true)
    }
}

impl App {
    /// Adds a second host beside the one that is there.
    pub(crate) fn add_second(&mut self) {
        self.add_host(&HostId(SECOND.into()));
    }

    /// The user opens the first workspace of this host.
    pub(crate) fn turn_to(&mut self, host: &str) {
        self.host = HostId(host.into());
        self.follow(told_by(host));
        self.driver.click(&list::row(&WorkspaceKey {
            host: self.host.clone(),
            id: "one".into(),
        }));
    }
}

#[test]
fn what_is_written_to_an_agent_stays_on_its_host() {
    let mut app = App::open_chat(Turn::default());
    app.add_second();
    app.driver.type_text("To the first");

    app.turn_to(SECOND);
    app.load("a", Status::Ready, true);
    assert_eq!(app.written(), "");
    app.driver.click(&composer::TEXT);
    app.driver.type_text("To the second");
    app.driver.wait(Duration::from_secs(1));

    let kept = app.driver.update(|_, cx| storage(cx).read("paseo-drafts"));
    let kept: Value = serde_json::from_str(&kept.expect("it is kept")).expect("JSON");
    let text = |host: &str| {
        let draft = &kept["state"]["drafts"][format!("agent:{host}:a")];
        draft["input"]["text"].clone()
    };
    assert_eq!(text(FIRST), "To the first");
    assert_eq!(text(SECOND), "To the second");

    app.turn_to(FIRST);
    app.load("a", Status::Ready, true);
    assert_eq!(app.written(), "To the first");
}

#[test]
fn messages_wait_for_the_agent_of_one_host() {
    let mut app = App::open_chat(Turn::default());
    app.add_second();
    let waits = composer::QUEUE;
    app.queue("a", &["m"]);
    assert!(app.is_there(&waits));

    app.turn_to(SECOND);
    app.load("a", Status::Ready, true);
    assert!(!app.is_there(&waits));
}

#[test]
fn a_host_hears_of_its_own_agents_only() {
    let mut app = App::open(WIDE);
    app.add_second();
    app.turn_to(FIRST);
    app.driver.click(&row("two"));
    assert_eq!(
        app.asked.take(),
        ["view a", "keep a b", "view c", "keep a b c"]
    );
    app.turn_to(SECOND);
    let told = app.asked.take();
    // The same names, but another host has to hear them.
    assert_eq!(
        told.last().map(String::as_str),
        Some("keep a b"),
        "{told:?}"
    );
    assert!(told.contains(&"view a".into()), "{told:?}");
}

#[test]
fn a_terminal_that_ended_on_one_host_runs_on_the_other() {
    let mut app = App::open(WIDE);
    app.add_second();
    app.turn_to(FIRST);
    app.list("one", &["t"]);
    app.driver.click(&terminal("t"));
    app.driver.wait(Duration::from_millis(150));
    app.show("t", granted("t"));
    app.show("t", FromTerminal::Ended(from(json!({ "terminalId": "t" }))));
    assert!(app.is_there(&names::TERMINAL_PROBLEM));

    app.turn_to(SECOND);
    app.list("one", &["t"]);
    app.driver.click(&terminal("t"));
    app.driver.wait(Duration::from_millis(150));
    assert!(!app.is_there(&names::TERMINAL_PROBLEM));
    app.show("t", granted("t"));
}

#[test]
fn a_folder_has_the_providers_of_its_host() {
    let mut app = App::open_chat(Turn::default());
    app.add_second();
    app.provide();
    let model = composer::MODEL;
    let offers = |app: &mut App| {
        app.driver.click(&model);
        app.settle();
        let is_there = app.is_there(&composer::model("mock", "large"));
        app.driver.press("escape");
        app.settle();
        is_there
    };
    assert!(offers(&mut app));

    app.turn_to(SECOND);
    app.load("a", Status::Ready, true);
    assert!(!offers(&mut app));
    app.provide();
    assert!(offers(&mut app));
}

#[test]
fn workspaces_of_two_hosts_stand_beside_each_other() {
    let mut app = App::open(WIDE);
    app.add_second();
    let rows = |app: &mut App| {
        [FIRST, SECOND].map(|host| {
            app.is_there(&list::row(&WorkspaceKey {
                host: HostId(host.into()),
                id: "two".into(),
            }))
        })
    };
    app.turn_to(FIRST);
    assert_eq!(rows(&mut app), [true, false], "the second has told nothing");
    app.load("a", Status::Ready, true);
    assert!(app.is_there(&composer::TEXT));

    app.turn_to(SECOND);
    assert_eq!(rows(&mut app), [true, true]);
    assert!(!app.is_there(&composer::TEXT), "its chat is not loaded");
    app.load("a", Status::Ready, true);
    assert!(app.is_there(&composer::TEXT));
}

impl App {
    pub(crate) fn remove_host(&mut self, host: &str) {
        let (screens, host) = (self.screens.clone(), HostId(host.into()));
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| screens.remove_host(&host, window, cx));
        });
        self.settle();
    }

    fn lists(&mut self, host: &str, workspace: &str) -> bool {
        self.is_there(&list::row(&WorkspaceKey {
            host: HostId(host.into()),
            id: workspace.into(),
        }))
    }
}

#[test]
fn a_removed_host_takes_its_workspaces_with_it() {
    let mut app = App::open(WIDE);
    app.add_second();
    app.turn_to(SECOND);
    app.turn_to(FIRST);
    app.load("a", Status::Ready, true);
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Hello");

    app.remove_host(SECOND);
    assert!(app.lists(FIRST, "one") && !app.lists(SECOND, "one"));
    assert_eq!(app.written(), "Hello");

    // Without its workspace, there is the page for a new one.
    app.add_second();
    app.turn_to(SECOND);
    app.remove_host(SECOND);
    assert!(app.lists(FIRST, "one") && !app.lists(SECOND, "one"));
    assert!(app.is_there(&form::PROJECT));
}

#[test]
fn a_host_that_is_reached_in_another_way_shows_the_same() {
    let mut app = App::open(WIDE);
    app.turn_to(FIRST);
    app.load("a", Status::Ready, true);
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Hello");

    app.add_host(&HostId(FIRST.into()));
    app.follow(told_by(FIRST));
    app.load("a", Status::Ready, true);
    assert_eq!(app.written(), "Hello");
    app.asked.take();
    app.driver.press("enter");
    let asked = app.asked.take();
    assert!(asked.iter().any(|what| what.contains("Hello")), "{asked:?}");
}

#[test]
fn the_last_workspace_waits_for_its_host_and_not_for_another() {
    let kept = Rc::new(Memory::default());
    let mut app = App::open_again(WIDE, &kept);
    app.add_second();
    app.turn_to(SECOND);
    drop(app);

    let mut app = App::open_again(WIDE, &kept);
    app.add_second();
    app.host = HostId(FIRST.into());
    app.follow(told_by(FIRST));
    assert!(!app.is_there(&form::PROJECT));
    let screens = app.screens.clone();
    let open = app.driver.update(|_, cx| screens.read(cx).open_host());
    assert_eq!(open, Some(HostId(SECOND.into())));
    app.host = HostId(SECOND.into());
    app.follow(told_by(SECOND));
    assert!(!app.is_there(&form::PROJECT));
    app.load("a", Status::Ready, true);
    assert!(app.is_there(&composer::TEXT));
}

#[test]
fn a_host_that_goes_away_leaves_the_workspace_of_another_alone() {
    let mut app = App::open(WIDE);
    app.add_second();
    app.turn_to(SECOND);
    app.turn_to(FIRST);
    app.load("a", Status::Ready, true);
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Hello");

    // The second one has no workspaces any more, and then can't be reached.
    app.host = HostId(SECOND.into());
    let empty = Told {
        directory: directory_with(vec![], &[]),
        ..told_by(SECOND)
    };
    app.follow(empty.clone());
    app.follow(Told {
        is_connected: false,
        ..empty
    });
    assert_eq!(app.written(), "Hello");
    app.asked.take();
    app.driver.press("enter");
    let asked = app.asked.take();
    assert!(asked.iter().any(|what| what.contains("Hello")), "{asked:?}");
}
