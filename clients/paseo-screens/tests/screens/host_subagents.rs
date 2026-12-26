//! Subagents that run on another host than the agent that started them.

use paseo_ui::question::YES;

use super::hosts::SECOND;
use super::subagents::child;
use super::*;

/// The chat of agent "a" on the first host, which started "b" in this workspace of the second.
fn started_there(workspace: &str, told: impl FnOnce(&mut Told)) -> App {
    let mut app = App::with_children(vec![], vec![]);
    app.add_second();
    let labels = json!({ "paseo.parent-agent-id": "a", "paseo.parent-server-id": "host" });
    let mut there = App::told(
        vec![child("b", workspace, &json!({ "labels": labels }))],
        true,
    );
    there.host = Some(SECOND.into());
    there.machine.label = "Attic".into();
    told(&mut there);
    app.tell_as(SECOND, there);
    app.asked.take();
    app.driver.click(&list::SUBAGENTS);
    app
}

fn row_of(kind: &str) -> Name {
    Name::of(kind, "b")
}

#[test]
fn a_subagent_on_another_host_says_which_one() {
    let badge = list::host_badge(&HostId(SECOND.into()));
    // Its workspace has the same ID as the open one.
    let mut app = started_there("one", |_| {});
    assert!(app.is_there(&row_of(list::SUBAGENT)));
    assert!(app.is_there(&row_of(list::SUBAGENT_PLACE)));
    let label = app.driver.find(&badge).expect("the badge");
    assert!(label.size.width > px(20.), "it has the name too");

    // Nothing is known of its workspace.
    let mut app = started_there("gone", |_| {});
    assert!(app.is_there(&row_of(list::SUBAGENT)));
    assert!(!app.is_there(&row_of(list::SUBAGENT_PLACE)));
}

#[test]
fn a_subagent_on_another_host_opens_there() {
    let mut app = started_there("one", |_| {});
    app.driver.click(&row_of(list::SUBAGENT));
    assert!(app.is_there(&agent_tab("b")));
    assert!(!app.is_there(&agent_tab("a")), "that is on the first host");
}

#[test]
fn a_subagent_is_archived_on_its_own_host() {
    let mut app = started_there("one", |_| {});
    app.driver.click(&list::ARCHIVE_FINISHED);
    assert_eq!(app.asked.take(), ["archive all ", "archive all b"]);

    let mut app = started_there("one", |_| {});
    app.driver.hover(&row_of(list::SUBAGENT));
    app.driver.click(&row_of(list::ARCHIVE_SUBAGENT));
    app.driver.click(&YES);
    assert_eq!(app.asked.take(), ["archive known b"]);
}
