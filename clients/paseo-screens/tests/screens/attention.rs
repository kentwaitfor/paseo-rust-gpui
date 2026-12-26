//! When an agent that is done counts as seen.

use super::*;

fn done() -> Value {
    json!({ "requiresAttention": true, "attentionReason": "finished" })
}

/// The chat of "a" is open, and "a" has just ended before the eyes of the user.
fn ended_in_front() -> App {
    ended_as(&done())
}

fn ended_as(attention: &Value) -> App {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.load("a", Status::Ready, true);
    app.driver.wait(Duration::from_millis(16));
    tell_of(&mut app, attention, true);
    assert_eq!(app.seen(), 0, "nobody did anything");
    app
}

fn tell_of(app: &mut App, attention: &Value, is_connected: bool) {
    let mut all = agents();
    all[0] = agent("a", "one", attention);
    app.tell_while(all, is_connected);
}

impl App {
    /// How often the daemon was told that "a" is seen.
    fn seen(&self) -> usize {
        let asked = self.asked.take();
        asked.iter().filter(|asked| *asked == "seen a").count()
    }
}

#[test]
fn a_press_in_the_chat_shows_that_it_is_seen() {
    let mut app = ended_in_front();
    app.driver.click(&chat::CHAT);
    assert_eq!(app.seen(), 1);
}

#[test]
fn going_into_the_box_shows_that_it_is_seen() {
    let mut app = ended_in_front();
    app.driver.click(&chat::CHAT);
    app.asked.take();
    app.driver.click(&composer::TEXT);
    assert_eq!(app.seen(), 1);
}

#[test]
fn choosing_its_tab_or_workspace_again_shows_that_it_is_seen() {
    for again in [agent_tab("a"), row("one")] {
        let mut app = ended_in_front();
        app.driver.click(&again);
        assert_eq!(app.seen(), 1, "{again:?}");
    }
}

#[test]
fn a_message_that_was_sent_shows_that_it_is_seen() {
    let mut app = ended_in_front();
    app.driver.type_text("Go on");
    assert_eq!(app.seen(), 0);
    app.driver.press("enter");
    assert_eq!(app.seen(), 1);
}

#[test]
fn a_new_connection_does_not() {
    let mut app = ended_in_front();
    tell_of(&mut app, &done(), false);
    tell_of(&mut app, &done(), true);
    assert_eq!(app.seen(), 0);
}

#[test]
fn a_press_while_the_daemon_is_away_counts_when_it_is_back() {
    let mut app = ended_in_front();
    tell_of(&mut app, &done(), false);
    app.driver.click(&chat::CHAT);
    assert_eq!(app.seen(), 0);
    tell_of(&mut app, &done(), true);
    assert_eq!(app.seen(), 1);
}

#[test]
fn a_question_is_seen_only_with_its_answer() {
    let asks = json!({ "requiresAttention": true, "attentionReason": "permission" });
    let mut app = ended_as(&asks);
    app.driver.click(&chat::CHAT);
    assert_eq!(app.seen(), 0);
}

#[test]
fn the_daemon_is_told_again_only_after_its_answer() {
    let mut app = ended_in_front();
    app.asked.is_slow.set(true);
    app.driver.click(&chat::CHAT);
    app.driver.click(&chat::CHAT);
    assert_eq!(app.seen(), 1);
}

#[test]
fn an_error_shows_and_the_next_press_tries_again() {
    let mut app = ended_in_front();
    app.asked.is_broken.set(true);
    app.driver.click(&chat::CHAT);
    assert_eq!(app.seen(), 1);
    assert!(app.is_there(&TOAST));
    app.asked.is_broken.set(false);
    app.driver.click(&chat::CHAT);
    assert_eq!(app.seen(), 1);
}

/// The user is with the chat there too, not only with the one in their pane.
#[test]
fn a_press_in_the_chat_in_the_explorer_shows_that_it_is_seen() {
    let mut app = App::open(WIDE);
    app.tell_files(vec![], true);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.load("a", Status::Ready, true);
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.look_away();
    app.drag_tab(&agent_tab("a"), &list::EXPLORER_TABS);
    tell_of(&mut app, &done(), true);
    assert_eq!(app.seen(), 0);
    app.driver.click(&chat::CHAT);
    assert_eq!(app.seen(), 1);
}
