//! Two hosts that use the same ids for their workspaces, agents and terminals, and have the same
//! folders.

use super::*;

const FIRST: &str = "host";
const SECOND: &str = "other";

fn told_by(host: &str) -> Told {
    Told {
        host: Some(host.into()),
        ..App::told(agents(), true)
    }
}

impl App {
    /// The host takes the place of the one before, and the user opens its first workspace.
    fn turn_to(&mut self, host: &str) {
        self.follow(told_by(host));
        self.driver.click(&list::row(&WorkspaceKey {
            host: HostId(host.into()),
            id: "one".into(),
        }));
    }
}

#[test]
fn what_is_written_to_an_agent_stays_on_its_host() {
    let mut app = App::open_chat(Turn::default());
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
