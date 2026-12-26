//! Agents that are archived with their tabs, and come back.

use super::*;

pub(crate) const REOPEN: &str = if cfg!(target_os = "macos") {
    "cmd-shift-t"
} else {
    "ctrl-shift-t"
};

const CLOSE: &str = if cfg!(target_os = "macos") {
    "cmd-w"
} else {
    "alt-shift-w"
};

/// Agents without their terminals, with the first one to see.
pub(crate) fn with_agents(all: Vec<Agent>) -> App {
    let mut app = App::open(WIDE);
    app.tell(all);
    app.driver.click(&row("one"));
    app.asked.take();
    app
}

pub(crate) fn close_agent(app: &mut App, id: &str) {
    app.driver.hover(&agent_tab(id));
    app.driver
        .click(&list::close_tab(&Subject::Agent(id.into())));
}

/// What was asked about archiving.
pub(crate) fn archived(app: &App) -> Vec<String> {
    let mut notes = app.asked.take();
    notes.retain(|note| note.starts_with("archive") || note.starts_with("bring"));
    notes
}

fn archive_message(app: &mut App) -> String {
    let heard = app.driver.heard(&names::AGENT_ARCHIVED);
    heard.and_then(|heard| heard.label).expect("a message")
}

pub(crate) fn gone(id: &str) -> Agent {
    agent(id, "one", &json!({ "archivedAt": TIME }))
}

pub(crate) fn there(id: &str) -> Agent {
    agent(id, "one", &json!({}))
}

/// The agents that have a tab, from left to right.
fn row_of_tabs(app: &mut App) -> String {
    let mut places: Vec<_> = ["a", "b", "c", "d"]
        .into_iter()
        .filter_map(|id| Some((app.driver.find(&agent_tab(id))?.left(), id)))
        .collect();
    places.sort_by(|(one, _), (other, _)| one.partial_cmp(other).unwrap());
    places.into_iter().map(|(_, id)| id).collect()
}

#[test]
fn an_agent_is_archived_with_its_tab_until_the_user_takes_it_back() {
    let all = || ["a", "b", "c"].map(there).to_vec();
    let mut app = with_agents(all());
    close_agent(&mut app, "b");
    assert!(!app.is_there(&YES), "nothing is lost");
    assert_eq!(archived(&app), ["archive b"]);
    assert_eq!(archive_message(&mut app), "Agent archived");
    assert_eq!(row_of_tabs(&mut app), "ac");
    // The daemon does not know it yet.
    app.tell(all());
    assert_eq!(row_of_tabs(&mut app), "ac");
    app.tell(vec![there("a"), gone("b"), there("c")]);

    app.driver.click(&names::UNDO_ARCHIVE);
    app.driver.wait(Duration::from_secs(1));
    assert!(!app.is_there(&names::AGENT_ARCHIVED));
    assert_eq!(archived(&app), ["bring back b"]);
    assert_eq!(row_of_tabs(&mut app), "abc", "where it was before");
    assert_eq!(app.asked.take(), Vec::<String>::new());
    app.tell(vec![there("a"), gone("b"), there("c")]);
    assert_eq!(row_of_tabs(&mut app), "abc");
    app.tell(all());
    assert_eq!(row_of_tabs(&mut app), "abc");
}

#[test]
fn a_running_agent_is_archived_after_a_question() {
    let running = agent("a", "one", &json!({ "status": "running" }));
    let mut app = with_agents(vec![running, there("b")]);
    close_agent(&mut app, "a");
    app.driver.click(&NO);
    assert!(archived(&app).is_empty());
    close_agent(&mut app, "a");
    app.driver.click(&YES);
    assert_eq!(archived(&app), ["archive a"]);
    assert_eq!(row_of_tabs(&mut app), "b");
}

#[test]
fn a_helper_stays_with_the_agent_that_started_it() {
    let helper = json!({ "labels": { "paseo.parent-agent-id": "a" } });
    let mut app = with_agents(vec![there("a"), there("b")]);
    app.tell(vec![there("a"), agent("b", "one", &helper)]);
    close_agent(&mut app, "b");
    assert!(archived(&app).is_empty());
    assert!(!app.is_there(&names::AGENT_ARCHIVED));
    assert_eq!(row_of_tabs(&mut app), "a");
    app.driver.press(REOPEN);
    assert!(archived(&app).is_empty());
    assert_eq!(row_of_tabs(&mut app), "ab");
}

#[test]
fn several_agents_are_archived_together() {
    let mut app = with_agents(["a", "b", "c", "d"].map(there).to_vec());
    app.list("one", &["t"]);
    let own = Subject::Agent("b".into());
    app.driver.right_click(&agent_tab("b"));
    app.driver.click(&list::tab_menu_item(&own, "close-others"));
    app.asked.take();
    app.driver.click(&YES);
    let notes = app.asked.take();
    assert!(notes.contains(&"archive all a c d".into()), "{notes:?}");
    assert!(notes.contains(&"close all t".into()), "{notes:?}");
    assert_eq!(archive_message(&mut app), "3 agents archived");
    assert_eq!(row_of_tabs(&mut app), "b");
    app.driver.click(&names::UNDO_ARCHIVE);
    let back = ["bring back a", "bring back c", "bring back d"];
    assert_eq!(archived(&app), back);
    assert_eq!(row_of_tabs(&mut app), "abcd");
    assert!(!app.is_there(&terminal("t")), "it has ended");
}

#[test]
fn an_agent_that_can_t_be_archived_comes_back() {
    let mut app = with_agents(vec![there("a"), there("b"), there("c")]);
    app.asked.keeps_agents.replace(Some("It is in use"));
    close_agent(&mut app, "a");
    app.driver.wait(Duration::ZERO);
    assert_eq!(app.said(), "It is in use");
    assert!(!app.is_there(&names::UNDO_ARCHIVE));
    assert_eq!(row_of_tabs(&mut app), "bca");
    app.asked.take();
    app.driver.press(REOPEN);
    assert!(archived(&app).is_empty(), "there is nothing to bring back");

    // Of several, only the last failure takes the message away, and nothing is said.
    app.driver.right_click(&agent_tab("b"));
    let own = Subject::Agent("b".into());
    app.driver.click(&list::tab_menu_item(&own, "close-right"));
    app.driver.click(&YES);
    app.driver.wait(Duration::from_secs(1));
    assert!(!app.is_there(&names::AGENT_ARCHIVED));
    assert_eq!(row_of_tabs(&mut app), "bca");
}

#[test]
fn the_keys_bring_closed_tabs_back_one_by_one() {
    let mut app = with_agents(["a", "b", "c"].map(there).to_vec());
    close_agent(&mut app, "a");
    app.tell(vec![gone("a"), there("b"), there("c")]);
    close_agent(&mut app, "c");
    app.tell(vec![gone("a"), there("b"), gone("c")]);
    app.asked.take();
    app.driver.press(REOPEN);
    app.driver.wait(Duration::from_secs(1));
    assert_eq!(archived(&app), ["bring back c"]);
    assert!(
        !app.is_there(&names::AGENT_ARCHIVED),
        "its button would do the same"
    );
    app.driver.click(&list::NEW_TAB);
    app.driver.click(&list::REOPEN_CLOSED);
    assert_eq!(archived(&app), ["bring back a"]);
    assert_eq!(row_of_tabs(&mut app), "abc");
    app.driver.press(REOPEN);
    assert!(archived(&app).is_empty());
}

#[test]
fn what_somebody_else_brought_back_is_left_out() {
    let mut app = with_agents(["a", "b", "c"].map(there).to_vec());
    for id in ["a", "b"] {
        close_agent(&mut app, id);
    }
    app.tell(vec![gone("a"), gone("b"), there("c")]);
    app.tell(vec![gone("a"), there("b"), there("c")]);
    app.asked.take();
    app.driver.press(REOPEN);
    assert_eq!(archived(&app), ["bring back a"]);
}

#[test]
fn an_agent_that_does_not_come_back_says_why() {
    let close = |app: &mut App| {
        for id in ["a", "b"] {
            close_agent(app, id);
        }
        app.tell(vec![gone("a"), gone("b"), there("c")]);
        app.asked.take();
    };
    let all = || ["a", "b", "c"].map(there).to_vec();

    let mut app = with_agents(all());
    close(&mut app);
    app.asked.keeps_agents.replace(Some("It is in use"));
    app.driver.press(REOPEN);
    app.driver.wait(Duration::ZERO);
    assert_eq!(app.said(), "It is in use");
    assert_eq!(row_of_tabs(&mut app), "bc");

    let mut app = with_agents(all());
    close(&mut app);
    app.asked.keeps_agents.replace(Some("Agent not found: b"));
    app.driver.press(REOPEN);
    app.driver.wait(Duration::ZERO);
    assert_eq!(archived(&app), ["bring back b", "bring back a"]);
    assert_eq!(row_of_tabs(&mut app), "c");

    let mut app = with_agents(all());
    close(&mut app);
    app.asked.has_diverged.set(true);
    app.driver.press(REOPEN);
    app.driver.wait(Duration::ZERO);
    assert!(app.said().starts_with("Reloaded agent, but"));
}

/// The daemon hears less of it, because the connection puts such wishes together.
#[test]
fn closing_and_reopening_fast_leaves_everything_in_its_place() {
    let mut app = with_agents(["a", "b", "c"].map(there).to_vec());
    app.driver.click(&agent_tab("b"));
    app.load("b", Status::Ready, true);
    for _ in 0..5 {
        app.driver.press(CLOSE);
        assert_eq!(row_of_tabs(&mut app), "ac");
        app.driver.press(REOPEN);
        assert_eq!(row_of_tabs(&mut app), "abc");
    }
    app.driver.wait(Duration::from_secs(1));
    assert!(app.is_there(&composer::TEXT));
    assert!(!app.is_there(&names::ARCHIVED));
    assert!(!app.is_there(&names::UNARCHIVING));
    assert!(!app.is_there(&names::AGENT_ARCHIVED));

    app.driver.press(CLOSE);
    app.tell(vec![there("a"), gone("b"), there("c")]);
    assert_eq!(row_of_tabs(&mut app), "ac");
    app.driver.press(REOPEN);
    assert_eq!(row_of_tabs(&mut app), "abc");
    app.tell(["a", "b", "c"].map(there).to_vec());
    app.load("b", Status::Ready, true);
    assert_eq!(row_of_tabs(&mut app), "abc");
    assert!(app.is_there(&composer::TEXT));
}

/// In a workspace of its own, a subagent is there because of its tab.
#[test]
fn a_subagent_of_another_workspace_is_archived_with_its_tab() {
    let helper = json!({ "labels": { "paseo.parent-agent-id": "a" } });
    let mut app = App::open(WIDE);
    app.tell(vec![
        there("a"),
        agent("c", "two", &helper),
        agent("d", "two", &json!({})),
    ]);
    app.driver.click(&row("one"));
    app.load("a", Status::Ready, true);
    assert_eq!(row_of_tabs(&mut app), "a");
    assert!(app.is_there(&list::SUBAGENTS));
    app.driver.click(&row("two"));
    assert_eq!(row_of_tabs(&mut app), "cd");
    app.asked.take();
    close_agent(&mut app, "c");
    assert_eq!(archived(&app), ["archive c"]);
    assert_eq!(archive_message(&mut app), "Agent archived");
    assert_eq!(row_of_tabs(&mut app), "d");
}
