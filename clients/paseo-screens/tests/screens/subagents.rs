//! What an agent started, above its message box.

use paseo_client::subagents::{Shown, Subagent};
use paseo_ui::question::{NO, YES};
use paseo_ui::toast::TOAST;

use super::find::find;
use super::*;

fn child(id: &str, workspace: &str, more: &Value) -> Agent {
    let mut all = json!({ "labels": { "paseo.parent-agent-id": "a" } });
    let more = more.as_object().expect("fields").clone();
    all.as_object_mut().expect("an object").extend(more);
    agent(id, workspace, &all)
}

fn inside(id: &str, status: &str) -> Subagent {
    Subagent {
        said: from(json!({
            "id": id, "parentAgentId": "a", "provider": "mock", "title": id, "description": null,
            "status": status, "createdAt": TIME, "updatedAt": TIME, "toolCallId": null,
        })),
        is_put_away: false,
    }
}

fn of(kind: &str, id: &str) -> Name {
    Name::of(kind, id)
}

impl App {
    /// The chat of the agent "a" is open.
    fn with_children(agents: Vec<Agent>, inside: Vec<Subagent>) -> Self {
        let mut app = Self::open(WIDE);
        let own = agent("a", "one", &json!({ "title": "Parent" }));
        app.tell([vec![own], agents].concat());
        app.driver.click(&row("one"));
        app.load("a", Status::Ready, true);
        app.start(inside);
        app.asked.take();
        app
    }

    fn start(&mut self, inside: Vec<Subagent>) {
        let shown = Shown::new(true, inside);
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_subagents(shown, window, cx)
            });
        });
    }

    fn summary(&mut self) -> Option<String> {
        self.driver.heard(&list::SUBAGENTS)?.label
    }

    fn press_in_row(&mut self, kind: &str, id: &str) {
        self.driver.hover(&of(list::SUBAGENT, id));
        self.driver.click(&of(kind, id));
    }

    fn message(&mut self) -> Option<String> {
        self.driver.heard(&TOAST)?.label
    }
}

#[test]
fn both_kinds_are_listed_above_the_box() {
    let mut app = App::with_children(vec![], vec![]);
    assert_eq!(app.summary(), None);
    assert!(!app.is_there(&list::TRACK));
    app.start(vec![inside("in", "running")]);
    assert_eq!(app.summary().as_deref(), Some("1 working"));

    let there = child("b", "two", &json!({ "model": "fast" }));
    let mut app = App::with_children(vec![there], vec![inside("in", "completed")]);
    assert_eq!(app.summary().as_deref(), Some("2 subagents"));
    app.driver.click(&list::SUBAGENTS);
    for id in ["b", "in"] {
        assert!(app.is_there(&of(list::SUBAGENT, id)), "{id}");
    }
    assert!(app.is_there(&of(list::SUBAGENT_FACTS, "b")));
    assert!(!app.is_there(&of(list::SUBAGENT_FACTS, "in")));
}

#[test]
fn a_subagent_opens_and_leads_back() {
    let none = json!({});
    let agents = vec![child("b", "one", &none), child("c", "two", &none)];
    let mut app = App::with_children(agents, vec![]);
    for (id, workspace) in [("b", "one"), ("c", "two")] {
        app.driver.click(&list::SUBAGENTS);
        app.driver.click(&of(list::SUBAGENT, id));
        assert!(!app.is_there(&list::SUBAGENTS_PANEL));
        app.load(id, Status::Ready, true);
        assert!(app.asked.take().contains(&format!("view {id}")));
        assert!(app.is_there(&agent_tab(id)));
        assert_eq!(app.is_there(&agent_tab("a")), workspace == "one");
        assert!(!app.is_there(&list::SUBAGENTS), "it started none");

        let starter = app.driver.heard(&list::STARTER).expect("a way back");
        assert_eq!(starter.label.as_deref(), Some("Back to Parent"));
        app.driver.click(&list::STARTER);
        assert_eq!(app.asked.take()[0], "view a");
        app.load("a", Status::Ready, true);
    }
}

#[test]
fn a_subagent_is_archived_after_a_question() {
    let running = child("b", "one", &json!({ "status": "running" }));
    let inside = vec![inside("done", "failed"), inside("busy", "running")];
    let mut app = App::with_children(vec![running], inside);
    app.driver.click(&list::SUBAGENTS);
    app.press_in_row(list::ARCHIVE_SUBAGENT, "b");
    app.driver.click(&NO);
    assert!(app.asked.take().is_empty());
    app.press_in_row(list::ARCHIVE_SUBAGENT, "b");
    app.driver.click(&YES);
    assert_eq!(app.asked.take(), ["archive known b"]);

    // What the provider runs is only archived when it is done, and without a question.
    assert!(!app.is_there(&of(list::ARCHIVE_SUBAGENT, "busy")));
    app.press_in_row(list::ARCHIVE_SUBAGENT, "done");
    assert_eq!(app.asked.take(), ["archive of a: done"]);
    assert_eq!(app.message(), None);
    app.asked.is_broken.set(true);
    app.press_in_row(list::ARCHIVE_SUBAGENT, "done");
    assert!(app.message().is_some());
}

#[test]
fn a_detached_subagent_opens() {
    let mut app = App::with_children(vec![child("b", "one", &json!({}))], vec![]);
    app.driver.click(&list::SUBAGENTS);
    app.press_in_row(list::DETACH_SUBAGENT, "b");
    app.driver.click(&YES);
    assert_eq!(app.asked.take(), ["detach b", "view b", "keep a b"]);

    let mut app = App::with_children(vec![child("b", "one", &json!({}))], vec![]);
    app.asked.is_broken.set(true);
    app.driver.click(&list::SUBAGENTS);
    app.press_in_row(list::DETACH_SUBAGENT, "b");
    app.driver.click(&YES);
    assert_eq!(app.asked.take(), ["detach b"]);
    assert!(app.message().is_some());
}

#[test]
fn all_that_are_done_are_archived_together() {
    let none = json!({});
    let agents = || {
        let running = child("d", "one", &json!({ "status": "running" }));
        vec![child("b", "one", &none), child("c", "one", &none), running]
    };
    let mut app = App::with_children(agents(), vec![inside("in", "completed")]);
    app.driver.click(&list::SUBAGENTS);
    app.asked.is_broken.set(true);
    app.driver.click(&list::ARCHIVE_FINISHED);
    assert_eq!(app.asked.take(), ["archive all b c", "archive of a: in"]);
    assert!(app.message().is_some());
    assert!(app.is_there(&list::NOT_ARCHIVED), "it can be tried again");

    // It is over as soon as another one is done.
    let done = [agents(), vec![child("e", "one", &none)]].concat();
    let own = agent("a", "one", &none);
    app.tell([vec![own], done].concat());
    assert!(!app.is_there(&list::NOT_ARCHIVED));
    assert!(app.is_there(&list::ARCHIVE_FINISHED));
}

fn key(id: &str) -> SubagentKey {
    let (agent, id) = ("a".into(), id.into());
    SubagentKey { agent, id }
}

fn tab_of(id: &str) -> Name {
    list::tab(&Subject::Subagent(key(id)))
}

#[test]
fn what_a_provider_runs_opens_in_a_pane_of_its_own() {
    let mut inner = inside("inner", "completed");
    inner.said.parent_subagent_id = Some(Some("in".into()));
    let mut own = inside("in", "running");
    own.said.subtitle = Some(Some(" fast · 3k tokens ".into()));
    let mut app = App::with_children(vec![], vec![own, inner]);
    assert_eq!(app.summary().as_deref(), Some("1 working"));
    app.driver.click(&list::SUBAGENTS);
    app.driver.click(&of(list::SUBAGENT, "in"));
    assert_eq!(app.asked.take(), ["view inside in", "view nothing"]);
    assert!(app.is_there(&tab_of("in")));
    for part in [
        names::SUBAGENT,
        chat::CHAT,
        chat::WORKING,
        list::PANE_SUBTITLE,
    ] {
        assert!(app.is_there(&part), "{part:?}");
    }
    assert!(!app.is_there(&composer::BOX), "nobody writes to it");
    assert!(!app.is_there(&list::STARTER));

    // Those that it started itself are above the way back.
    assert_eq!(app.summary().as_deref(), Some("1 subagent"));
    app.driver.click(&list::SUBAGENTS);
    app.driver.click(&list::ARCHIVE_FINISHED);
    assert_eq!(
        app.asked.take(),
        ["archive all ", "archive of a in in: inner"]
    );
    // All of them were done, so the list closed.
    app.driver.click(&list::SUBAGENTS);
    app.driver.click(&of(list::SUBAGENT, "inner"));
    assert_eq!(app.asked.take(), ["view inside inner"]);
    assert_eq!(app.summary(), None);

    app.driver.click(&list::OPEN_PARENT);
    assert_eq!(app.asked.take(), ["view inside nothing", "view a"]);
    assert!(!app.is_there(&names::SUBAGENT));
    // Its tab closes without a question.
    app.driver.click(&tab_of("in"));
    app.asked.take();
    app.driver.hover(&tab_of("in"));
    app.driver
        .click(&list::close_tab(&Subject::Subagent(key("in"))));
    assert!(!app.is_there(&tab_of("in")));
}

#[test]
fn a_search_in_what_a_provider_runs_fails_as_in_the_original() {
    let mut app = App::with_children(vec![], vec![inside("in", "running")]);
    app.driver.click(&list::SUBAGENTS);
    app.driver.click(&of(list::SUBAGENT, "in"));
    app.asked.take();
    find(&mut app);
    assert!(app.is_there(&chat::FIND));
    assert!(!app.is_there(&chat::FIND_FAILURE));
    app.driver.type_text("hello");
    app.driver.wait(Duration::from_millis(130));
    assert!(app.is_there(&chat::FIND_FAILURE));
    assert!(app.asked.take().is_empty(), "the daemon has no such chat");

    app.driver.click(&agent_tab("a"));
    app.driver.click(&tab_of("in"));
    assert!(!app.is_there(&chat::FIND), "it ends with another tab");
}

#[test]
fn an_older_daemon_shows_no_subagents() {
    let mut app = App::with_children(vec![], vec![inside("in", "running")]);
    app.follow(Told {
        host: Some("host".into()),
        is_connected: true,
        directory: directory(vec![agent("a", "one", &json!({}))]),
        ..Told::default()
    });
    app.driver.click(&list::SUBAGENTS);
    app.asked.take();
    app.driver.click(&of(list::SUBAGENT, "in"));
    assert!(app.is_there(&names::SUBAGENT_UNSUPPORTED));
    assert_eq!(app.asked.take(), ["view nothing"]);
}
