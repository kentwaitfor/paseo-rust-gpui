//! The commands of Paseo itself, which are about the agent.

use super::archiving::{archived, with_agents};
use super::*;

#[test]
fn exit_archives_the_agent_without_a_question() {
    let none = json!({});
    let mut app = with_agents(vec![agent("a", "one", &none), agent("b", "one", &none)]);
    app.load("a", Status::Ready, true);
    app.driver.type_text("/ex");
    app.asked.take();
    app.driver.press("enter");
    assert!(!app.is_there(&YES));
    assert_eq!(archived(&app), ["archive known a"]);
    assert!(!app.is_there(&agent_tab("a")));
    assert!(app.is_there(&agent_tab("b")));
    assert!(!app.is_there(&names::AGENT_ARCHIVED), "nothing tells of it");
}

#[test]
fn clear_starts_a_new_agent_like_this_one_in_its_tab() {
    let said = json!({ "cwd": "/deep", "model": "large", "currentModeId": "do" });
    let mut app = with_agents(vec![agent("a", "one", &said)]);
    app.look_away();
    app.load("a", Status::Ready, true);
    app.driver.type_text("/new");
    app.driver.press("escape");
    app.driver.type_text("/new");
    app.asked.take();
    app.driver.press("enter");
    assert_eq!(archived(&app), ["archive known a"]);
    assert!(!app.is_there(&agent_tab("a")));
    let draft = app.draft();
    assert!(app.is_there(&list::tab(&draft)));
    app.provide_in("/deep");
    assert_eq!(app.model(), "Select model (large)");
    assert_eq!(app.written(), "");
    app.driver.type_text("Go");
    app.asked.take();
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["start mock large do in one /deep: Go"]);
}

#[test]
fn an_agent_that_can_t_be_archived_gets_its_tab_back() {
    let mut app = with_agents(vec![agent("a", "one", &json!({}))]);
    app.load("a", Status::Ready, true);
    app.asked.keeps_agents.replace(Some("It is in use"));
    app.driver.type_text("/exit");
    app.driver.press("enter");
    app.driver.wait(Duration::from_millis(16));
    assert!(app.is_there(&agent_tab("a")));
}
