//! What the daemon hears of the user. The cases are those of the original's own tests.

use std::time::Duration;

use paseo_client::connection::{Connection, State};
use paseo_client::presence::{Focus, Presence};
use paseo_client::time::Moment;
use paseo_protocol::WSClientType;
use serde_json::{Value, json};

use crate::support::{Pong, Rig, ms, settings};

struct App {
    rig: Rig,
    presence: Presence,
}

fn agent(id: &str) -> Focus {
    Focus {
        agent: Some(id.into()),
        terminal: None,
    }
}

fn terminal(id: &str) -> Focus {
    Focus {
        agent: None,
        terminal: Some(id.into()),
    }
}

impl App {
    /// It is connected since 1970-01-01T00:16:40, and the daemon heard of it.
    fn new() -> Self {
        let mut rig = Rig::new(settings());
        let mut presence = Presence::new(rig.now);
        rig.connect();
        rig.welcome(0);
        let now = rig.now;
        rig.does(|connection, _| presence.tick(now, connection));
        let mut app = Self { rig, presence };
        app.told();
        app
    }

    fn wait(&mut self, time: u64) {
        self.rig.now.steady += ms(time);
        self.rig.now.wall += ms(time);
    }

    fn does(&mut self, act: impl FnOnce(&mut Presence, Moment, &mut Connection)) {
        let presence = &mut self.presence;
        self.rig
            .does(|connection, now| act(presence, now, connection));
    }

    /// The reports since the last call.
    fn told(&mut self) -> Vec<Value> {
        let sent = std::mem::take(&mut self.rig.sent).into_iter();
        let all = sent.map(|(_, message)| match &message["message"] {
            Value::Null => message,
            inner => inner.clone(),
        });
        all.filter(|message| message["type"] == "client_heartbeat")
            .collect()
    }

    fn last(&mut self) -> Value {
        self.told().pop().expect("a report")
    }
}

#[test]
fn a_report_says_all_of_it() {
    let mut app = App::new();
    app.wait(5250);
    app.does(|presence, now, connection| presence.set_focus(now, connection, agent("a")));
    let expected = json!({
        "type": "client_heartbeat", "deviceType": "web",
        "focusedAgentId": "a", "focusedTerminalId": null,
        "lastActivityAt": "1970-01-01T00:16:45.250Z",
        "appVisible": true, "appVisibilityChangedAt": "1970-01-01T00:16:40.000Z",
    });
    assert_eq!(app.told(), [expected]);
    app.does(|presence, now, connection| presence.set_focus(now, connection, terminal("t")));
    let told = app.last();
    assert_eq!(told["focusedAgentId"], json!(null));
    assert_eq!(told["focusedTerminalId"], "t");
    app.does(|presence, now, connection| presence.set_focus(now, connection, terminal("t")));
    assert_eq!(app.told().len(), 0, "nothing is different");
}

#[test]
fn a_phone_says_that_it_is_one() {
    let mut settings = settings();
    settings.introduction.kind = WSClientType::Mobile;
    let mut app = App::new();
    app.rig = Rig::connected_with(settings, Pong::After(ms(0)));
    app.does(|presence, now, connection| presence.tick(now, connection));
    assert_eq!(app.last()["deviceType"], "mobile");
}

#[test]
fn what_the_user_does_is_told_at_most_every_five_seconds() {
    let mut app = App::new();
    for (wait, told) in [(0, 1), (4999, 0), (1, 1)] {
        app.wait(wait);
        app.does(|presence, now, connection| presence.did_something(now, connection));
        assert_eq!(app.told().len(), told, "{wait}");
    }
    // A change does not wait.
    app.does(|presence, now, connection| presence.set_focus(now, connection, agent("b")));
    assert_eq!(app.told().len(), 1);
}

#[test]
fn it_is_told_again_every_fifteen_seconds() {
    let mut app = App::new();
    assert_eq!(app.presence.wake_at(), Some(Duration::from_secs(15)));
    app.wait(15_000);
    app.does(|presence, now, connection| presence.tick(now, connection));
    assert_eq!(app.last()["lastActivityAt"], "1970-01-01T00:16:40.000Z");
    assert_eq!(app.presence.wake_at(), Some(Duration::from_secs(30)));
}

#[test]
fn work_in_other_apps_counts_too_but_never_moves_the_time_back() {
    let mut app = App::new();
    app.wait(15_000);
    app.does(|presence, now, connection| {
        presence.set_idle(now, ms(2000));
        presence.tick(now, connection);
    });
    assert_eq!(app.last()["lastActivityAt"], "1970-01-01T00:16:53.000Z");
    app.does(|presence, now, connection| {
        presence.set_idle(now, ms(20_000));
        presence.tick(now, connection);
    });
    assert_eq!(app.last()["lastActivityAt"], "1970-01-01T00:16:53.000Z");
}

#[test]
fn it_says_since_when_the_app_is_to_see() {
    let mut app = App::new();
    app.does(|presence, now, connection| presence.set_visible(now, connection, true));
    assert_eq!(app.told().len(), 0);
    app.wait(2000);
    app.does(|presence, now, connection| presence.set_visible(now, connection, false));
    let hidden = app.last();
    assert_eq!(hidden["appVisible"], false);
    assert_eq!(hidden["appVisibilityChangedAt"], "1970-01-01T00:16:42.000Z");
    assert_eq!(hidden["lastActivityAt"], "1970-01-01T00:16:40.000Z");
    app.wait(8000);
    app.does(|presence, now, connection| presence.set_visible(now, connection, true));
    let back = app.last();
    assert_eq!(back["appVisible"], true);
    assert_eq!(back["appVisibilityChangedAt"], "1970-01-01T00:16:50.000Z");
    assert_eq!(back["lastActivityAt"], "1970-01-01T00:16:50.000Z");
}

#[test]
fn nothing_is_told_without_a_connection() {
    let mut rig = Rig::new(settings());
    let presence = Presence::new(rig.now);
    rig.connect();
    let mut app = App { rig, presence };
    app.does(|presence, now, connection| {
        presence.did_something(now, connection);
        presence.set_focus(now, connection, agent("a"));
        presence.set_visible(now, connection, false);
    });
    assert_eq!(app.told().len(), 0);
    assert_eq!(app.presence.wake_at(), None);
    app.rig.welcome(0);
    assert_eq!(app.rig.connection.state(), &State::Connected);
    // What was not told is no reason to wait.
    app.does(|presence, now, connection| presence.did_something(now, connection));
    assert_eq!(app.last()["focusedAgentId"], "a");
}
