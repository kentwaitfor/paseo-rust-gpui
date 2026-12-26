//! What the menu of an agent's tab does.

use super::archiving::with_agents;
use super::*;

fn runs(id: &str, session: Option<&str>) -> Agent {
    let kept = session.map(|id| json!({ "provider": "codex", "sessionId": id }));
    agent(
        id,
        "one",
        &json!({ "provider": "codex", "persistence": kept }),
    )
}

fn choose(app: &mut App, id: &str, what: &str) {
    let own = Subject::Agent(id.into());
    app.driver.right_click(&list::tab(&own));
    app.driver.click(&list::tab_menu_item(&own, what));
    app.driver.wait(Duration::from_millis(50));
    app.driver.wait(Duration::ZERO);
}

#[test]
fn an_agent_is_loaded_again() {
    let mut app = with_agents(vec![runs("a", None), runs("b", None)]);
    app.asked.is_slow.set(true);
    choose(&mut app, "a", "reload-agent");
    assert_eq!(app.asked.take(), ["reload a"]);
    app.driver.wait(Duration::from_secs(60));
    assert_eq!(app.said(), "Reloading agent...", "as long as it takes");

    app.asked.is_slow.set(false);
    choose(&mut app, "a", "reload-agent");
    assert_eq!(app.said(), "Reloaded agent");
    app.asked.has_diverged.set(true);
    choose(&mut app, "a", "reload-agent");
    assert!(app.said().contains("doesn't match this chat"));
    app.asked.keeps_agents.replace(Some("It is in use"));
    choose(&mut app, "a", "reload-agent");
    assert!(app.said().contains("It is in use"));
}

#[test]
fn a_menu_says_why_an_agent_is_loaded_again() {
    let mut app = with_agents(vec![runs("a", None)]);
    let own = Subject::Agent("a".into());
    let item = list::tab_menu_item(&own, "reload-agent");
    let tooltip = Name::of(item.as_str(), "tooltip");
    app.driver.right_click(&list::tab(&own));
    app.driver.hover(&item);
    assert!(!app.is_there(&tooltip));
    app.driver.wait(Duration::from_millis(300));
    app.driver.wait(Duration::ZERO);
    let shown = app.driver.find(&tooltip).expect("a tooltip");
    let item = app.driver.find(&item).expect("the item");
    assert!(shown.left() >= item.right() || shown.right() <= item.left());
    app.driver
        .hover(&list::tab_menu_item(&own, "copy-agent-id"));
    app.driver.wait(Duration::from_millis(200));
    app.driver.wait(Duration::ZERO);
    assert!(!app.is_there(&tooltip));
}

#[test]
fn the_command_that_goes_on_in_a_terminal_is_copied() {
    let mut app = with_agents(vec![runs("a", Some("s-1")), runs("b", None)]);
    choose(&mut app, "a", "copy-resume-command");
    let copied = app.driver.update(|_, cx| cx.read_from_clipboard()?.text());
    assert_eq!(copied.as_deref(), Some("codex resume s-1"));
    assert_eq!(app.said(), "Copied resume command");
    choose(&mut app, "b", "copy-resume-command");
    assert_eq!(app.said(), "Resume ID not available");
}

#[test]
fn an_agent_gets_another_name() {
    let mut app = with_agents(vec![runs("a", None)]);
    let dialog = names::rename_agent("a");
    choose(&mut app, "a", "rename");
    app.driver.type_text(" Plan ");
    app.driver.press("enter");
    app.settle();
    assert_eq!(app.asked.take(), ["rename a Plan"]);
    assert!(!app.is_there(&dialog));
}

/// As in a browser, where the button that was pressed has the keyboard.
#[test]
fn a_menu_that_came_from_the_cross_leads_back_to_it() {
    let mut app = App::open_chat(Turn::default());
    app.driver.click(&agent_tab("a"));
    let cross = list::close_tab(&Subject::Agent("a".into()));
    app.driver.right_click(&cross);
    app.driver.wait(Duration::from_millis(200));
    app.driver.press("escape");
    app.driver.wait(Duration::from_millis(200));
    assert!(app.driver.has_focus(&cross));
    app.driver.right_click(&agent_tab("a"));
    app.driver.wait(Duration::from_millis(200));
    app.driver.press("escape");
    app.driver.wait(Duration::from_millis(200));
    assert!(app.driver.has_focus(&agent_tab("a")));
}
