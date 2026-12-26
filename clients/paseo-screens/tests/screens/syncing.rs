//! How far a chat is behind the daemon, and what it says about that.

use super::*;

use paseo_client::chat::{Content, Reply};
use paseo_ui::toast::{self, Toast};

use super::rewind::said;

const FRAME: Duration = Duration::from_millis(16);

/// Two agents in the open workspace.
fn opened() -> App {
    let mut app = App::open(WIDE);
    tell(&mut app, true);
    app.driver.click(&row("one"));
    app
}

fn tell(app: &mut App, is_connected: bool) {
    let none = json!({});
    let agents = vec![agent("a", "one", &none), agent("b", "one", &none)];
    app.tell_while(agents, is_connected);
}

/// With one reply that was there before.
fn hear(app: &mut App, status: Status) {
    let mut open = OpenChat::default();
    let reply = Reply {
        text: "Hello".into(),
        message_id: None,
    };
    let row = said(Content::Reply(reply));
    open.chat.rows.settled = [Arc::new(row)].into_iter().collect();
    app.follow_open("a", status, open);
}

fn settle(app: &mut App) {
    for _ in 0..20 {
        app.driver.wait(FRAME);
    }
}

fn failure() -> Failure {
    Failure::TimedOut("It took too long".into())
}

/// What the notice over the chat says.
fn notice(app: &mut App) -> Option<String> {
    settle(app);
    let names = [names::RECONNECTING, names::UPDATING];
    let mut said = names.iter().filter_map(|name| app.driver.heard(name));
    let one = said.next();
    assert!(said.next().is_none());
    one.map(|heard| {
        assert_eq!(heard.role, "Alert");
        heard.label.expect("it has a text")
    })
}

#[test]
fn a_chat_tells_that_it_waits_until_it_is_up_to_date() {
    let mut app = opened();
    hear(&mut app, Status::Ready);
    assert_eq!(notice(&mut app), None);
    tell(&mut app, false);
    assert_eq!(notice(&mut app).as_deref(), Some("Reconnecting"));
    // The connection is there again, but nobody knows yet what is missing.
    hear(&mut app, Status::Reattaching);
    tell(&mut app, true);
    assert_eq!(notice(&mut app).as_deref(), Some("Reconnecting"));
    hear(&mut app, Status::Pending);
    assert_eq!(notice(&mut app).as_deref(), Some("Updating messages"));
    hear(&mut app, Status::Ready);
    assert_eq!(notice(&mut app), None);
}

#[test]
fn a_quick_check_and_a_first_page_have_no_notice() {
    let mut app = opened();
    app.load("a", Status::Pending, false);
    assert_eq!(notice(&mut app), None);
    hear(&mut app, Status::Checking);
    assert_eq!(notice(&mut app), None);
}

#[test]
fn the_notice_stays_from_one_tab_to_another() {
    let mut app = opened();
    let chat = |status| ShownChat {
        status,
        open: Some(Arc::new({
            let mut open = OpenChat::default();
            open.is_synced = true;
            open
        })),
    };
    let chats: chats::Shown = ["a", "b"]
        .map(|id| (id.to_owned(), chat(Status::Ready)))
        .into_iter()
        .collect();
    let screens = app.screens.clone();
    app.driver.update(|window, cx| {
        screens.update(cx, |screens, cx| {
            screens.follow_chats(&host(), chats, window, cx)
        });
    });
    tell(&mut app, false);
    assert_eq!(notice(&mut app).as_deref(), Some("Reconnecting"));
    app.driver.click(&list::tab(&Subject::Agent("b".into())));
    assert!(app.is_there(&names::RECONNECTING));
    assert_eq!(notice(&mut app).as_deref(), Some("Reconnecting"));
}

#[test]
fn a_message_takes_the_place_of_the_notice() {
    let mut app = opened();
    hear(&mut app, Status::Ready);
    tell(&mut app, false);
    settle(&mut app);
    app.driver
        .update(|_, cx| toast::show(Toast::error("It failed"), cx));
    app.driver.wait(FRAME);
    assert!(app.is_there(&TOAST));
    assert!(!app.is_there(&names::RECONNECTING));
    app.driver.wait(Duration::from_millis(3200));
    assert_eq!(notice(&mut app).as_deref(), Some("Reconnecting"));
    assert!(!app.is_there(&TOAST));
}

#[test]
fn a_chat_that_did_not_get_its_newest_messages_can_ask_again() {
    let mut app = opened();
    hear(&mut app, Status::Ready);
    assert!(!app.is_there(&names::NOT_UPDATED));
    hear(&mut app, Status::Failed(failure()));
    assert!(app.is_there(&names::NOT_UPDATED));
    assert!(!app.is_there(&names::CHAT_FAILED));
    app.asked.take();
    app.driver.click(&names::UPDATE_AGAIN);
    assert_eq!(app.asked.take(), ["retry a"]);

    hear(&mut app, Status::Retrying(Some(failure())));
    let label = app
        .driver
        .heard(&names::UPDATE_AGAIN)
        .and_then(|it| it.label);
    assert_eq!(label.as_deref(), Some("Retrying…"));
    app.driver.click(&names::UPDATE_AGAIN);
    assert_eq!(app.asked.take(), [""; 0]);
    hear(&mut app, Status::Ready);
    assert!(!app.is_there(&names::NOT_UPDATED));
}

#[test]
fn a_lost_connection_counts_more_than_a_failure() {
    let mut app = opened();
    hear(&mut app, Status::Failed(failure()));
    tell(&mut app, false);
    assert!(!app.is_there(&names::NOT_UPDATED));
    assert_eq!(notice(&mut app).as_deref(), Some("Reconnecting"));
}

#[test]
fn a_kept_chat_shows_before_the_daemon_said_who_it_is() {
    let mut app = opened();
    let none = json!({});
    let agents = vec![agent("a", "one", &none), agent("b", "one", &none)];
    app.asked.take();
    app.follow(Told {
        host: None,
        ..App::told(agents, false)
    });
    app.driver.click(&agent_tab("b"));
    assert!(app.asked.take().contains(&"view b".to_owned()));
}
