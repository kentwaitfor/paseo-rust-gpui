//! The chat of an agent that is archived.

use paseo_client::directory::Wanted;

use super::archiving::{REOPEN, archived, close_agent, gone, there, with_agents};
use super::*;

impl App {
    /// The daemon knows all of this but for what the user wants of "a".
    fn tell_with_wish(&mut self, agents: Vec<Agent>, wanted: Wanted) {
        let mut told = Self::told(agents, true);
        told.directory.archiving = Arc::new([("a".to_owned(), wanted)].into());
        self.follow(told);
    }
}

/// The agent "a" is archived, and its chat is open.
fn opened() -> App {
    let mut app = with_agents(vec![there("a"), there("b")]);
    close_agent(&mut app, "a");
    app.tell(vec![gone("a"), there("b")]);
    app.driver.press(REOPEN);
    app.load("a", Status::Ready, true);
    app.settle();
    app.asked.take();
    app
}

fn has_box(app: &mut App) -> bool {
    app.is_there(&composer::BOX)
}

#[test]
fn an_archived_agent_has_a_button_in_place_of_its_box() {
    let mut app = opened();
    assert!(app.is_there(&chat::CHAT));
    assert!(app.is_there(&names::ARCHIVED));
    assert!(!has_box(&mut app));
    app.driver.press("escape");
    assert!(app.asked.take().is_empty(), "there is nothing to stop");

    app.driver.click(&names::UNARCHIVE);
    assert_eq!(archived(&app), ["bring back known a"]);
    app.tell_with_wish(vec![gone("a"), there("b")], Wanted::Active);
    assert!(app.is_there(&names::UNARCHIVING));
    assert!(!app.is_there(&names::UNARCHIVE));
    assert!(!has_box(&mut app));

    app.tell(vec![there("a"), there("b")]);
    assert!(!app.is_there(&names::UNARCHIVING));
    assert!(has_box(&mut app));
    assert!(app.driver.has_focus(&composer::TEXT));
}

#[test]
fn a_cover_is_over_the_chat_while_its_agent_is_archived() {
    let mut app = with_agents(vec![there("a"), there("b")]);
    app.load("a", Status::Ready, true);
    assert!(!app.is_there(&names::ARCHIVING));
    app.tell_with_wish(vec![there("a"), there("b")], Wanted::Archived);
    let cover = app.driver.find(&names::ARCHIVING).expect("a cover");
    let chat = app.driver.find(&chat::CHAT).expect("the chat");
    assert_eq!(chat, cover);
    assert!(!has_box(&mut app));
    app.tell(vec![there("a"), there("b")]);
    assert!(!app.is_there(&names::ARCHIVING));
    assert!(has_box(&mut app));
}

#[test]
fn what_was_not_sent_is_there_again_with_the_agent() {
    let mut app = with_agents(vec![there("a"), there("b")]);
    app.load("a", Status::Ready, true);
    app.driver.type_text("Not sent");
    close_agent(&mut app, "a");
    app.tell(vec![gone("a"), there("b")]);
    app.driver.press(REOPEN);
    app.load("a", Status::Ready, true);
    assert!(!has_box(&mut app));
    app.driver.click(&names::UNARCHIVE);
    app.tell(vec![there("a"), there("b")]);
    app.load("a", Status::Ready, true);
    assert_eq!(app.written(), "Not sent");
}

#[test]
fn an_agent_that_stays_archived_says_why() {
    let mut app = opened();
    app.asked.keeps_agents.replace(Some("It is in use"));
    app.driver.click(&names::UNARCHIVE);
    app.driver.wait(Duration::ZERO);
    assert!(app.is_there(&names::UNARCHIVE_ERROR));
    assert!(!app.is_there(&TOAST));
    app.asked.keeps_agents.replace(None);
    app.asked.has_diverged.set(true);
    app.driver.click(&names::UNARCHIVE);
    app.driver.wait(Duration::ZERO);
    assert!(!app.is_there(&names::UNARCHIVE_ERROR));
    assert!(app.said().starts_with("Reloaded agent, but"));
}

#[test]
fn without_the_daemon_nothing_can_be_made_active() {
    let mut app = opened();
    app.tell_while(vec![gone("a"), there("b")], false);
    app.driver.click(&names::UNARCHIVE);
    assert!(archived(&app).is_empty());
}

#[test]
fn the_tab_of_an_archived_agent_closes_without_more() {
    let mut app = opened();
    app.driver.wait(Duration::from_secs(10));
    close_agent(&mut app, "a");
    assert!(archived(&app).is_empty());
    assert!(!app.is_there(&names::AGENT_ARCHIVED));
    assert!(!app.is_there(&agent_tab("a")));
}

#[test]
fn an_agent_that_somebody_else_archives_loses_its_tab() {
    let mut app = with_agents(vec![there("a"), there("b")]);
    app.tell(vec![gone("a"), there("b")]);
    assert!(!app.is_there(&agent_tab("a")));
    assert!(app.is_there(&agent_tab("b")));
    assert_eq!(app.asked.take(), ["view b", "keep b"]);
}

#[test]
fn it_is_a_little_higher_than_the_box() {
    let mut app = opened();
    let own = app.driver.find(&names::ARCHIVED).expect("the card");
    app.driver.click(&agent_tab("b"));
    app.load("b", Status::Ready, true);
    let own_box = app.driver.find(&composer::BOX).expect("a box");
    assert_eq!(own.left(), own_box.left());
    assert_eq!(own.right(), own_box.right());
    assert_eq!(own.bottom(), own_box.bottom() - px(16.));
    // The button, with space and a line around it.
    assert_eq!(own.size.height, px(32. + 2. * 16. + 2.));
}
