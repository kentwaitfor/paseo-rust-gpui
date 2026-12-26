//! What an agent runs in the background, as a daemon tells it.

use std::collections::BTreeSet;

use paseo_client::background_work::{BackgroundWork, Progress, StopToken, Stopping, Wish};
use serde_json::{Value, json};

use crate::support::{Pong, Rig, ms, server_info, settings};

const EVENTS: &str = "session.events.set_subscription.request";
const LIST: &str = "agent.background_work.list.request";
const STOP: &str = "agent.background_work.stop.request";

struct Story {
    rig: Rig,
    work: BackgroundWork,
}

impl Story {
    /// The user looks at agent "a".
    fn new(features: &Value) -> Self {
        let mut rig = Rig::new(settings());
        rig.pong_by_default(Pong::After(ms(0)));
        rig.connect();
        let mut own = Self {
            rig,
            work: BackgroundWork::default(),
        };
        own.connected(0, features);
        own.rig
            .does(|connection, now| own.work.follow(now, connection, &these(&["a"])));
        own.hear();
        own
    }

    fn connected(&mut self, daemon: usize, features: &Value) {
        self.rig.open(daemon);
        let mut all = json!({ "ownedSubscriptions": true });
        let more = features.as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(more);
        self.rig.say(daemon, &server_info(&all));
        self.hear();
    }

    /// Hands on what came since the last time.
    fn hear(&mut self) {
        while !self.rig.effects.is_empty() {
            let effects = std::mem::take(&mut self.rig.effects);
            self.rig.does(|connection, now| {
                for effect in effects {
                    self.work.hear(now, connection, effect);
                }
            });
        }
    }

    fn follow(&mut self, agents: &[&str]) {
        self.rig
            .does(|connection, now| self.work.follow(now, connection, &these(agents)));
        self.hear();
    }

    fn act(&mut self, wish: Wish) {
        self.rig
            .does(|connection, now| self.work.act(now, connection, "a", wish));
        self.hear();
    }

    fn answer(&mut self, daemon: usize, to: &str, mut payload: Value) {
        let asked = self.rig.asked(daemon);
        assert_eq!(asked["type"], to);
        payload["requestId"] = asked["requestId"].clone();
        let kind = to.replace(".request", ".response");
        self.rig
            .say(daemon, &json!({ "type": kind, "payload": payload }));
        self.hear();
    }

    fn grant(&mut self, daemon: usize) {
        let granted = json!({ "events": [], "subscriptionId": "s" });
        self.answer(daemon, EVENTS, granted);
    }

    fn list(&mut self, daemon: usize, items: &Value) {
        let list = json!({ "agentId": "a", "items": items, "error": null });
        self.answer(daemon, LIST, list);
    }

    fn update(&mut self, agent: &str, items: &Value) {
        let payload = json!({ "subscriptionId": "s", "agentId": agent, "items": items });
        let update = json!({ "type": "agent.background_work.update", "payload": payload });
        self.rig.say(0, &update);
        self.hear();
    }

    /// How far it is, and the titles.
    fn shown(&self) -> (Progress, Vec<String>) {
        self.shown_of("a")
    }

    fn shown_of(&self, agent: &str) -> (Progress, Vec<String>) {
        let work = self.work.shown().get(agent);
        let rows = work.rows();
        let titles = rows.iter().map(|row| row.item.title().to_owned());
        (work.progress, titles.collect())
    }

    fn stopping(&self) -> Vec<(bool, Option<Stopping>)> {
        let rows = self.work.shown().get("a").rows();
        rows.iter().map(|row| (row.is_live, row.stopping)).collect()
    }
}

fn these(agents: &[&str]) -> BTreeSet<String> {
    agents.iter().map(|&agent| agent.to_owned()).collect()
}

fn both() -> Value {
    json!({ "agentBackgroundWork": true, "agentBackgroundWorkStop": true })
}

fn items(names: &[&str]) -> Value {
    let item = |name: &&str| {
        json!({
            "id": name, "kind": "shell", "description": name, "canStop": true, "stopToken": name,
            "startedAt": "2026-01-01T00:00:00.000Z",
        })
    };
    names.iter().map(item).collect()
}

fn titles(progress: Progress, all: &[&str]) -> (Progress, Vec<String>) {
    (progress, all.iter().map(|&one| one.to_owned()).collect())
}

fn token(name: &str) -> StopToken {
    StopToken(name.into())
}

#[test]
fn the_list_follows_what_the_daemon_tells_of_this_agent() {
    let mut story = Story::new(&both());
    assert_eq!(story.shown(), titles(Progress::Waiting, &[]));
    story.grant(0);
    // A change that comes first is newer than the list.
    story.update("a", &items(&["one"]));
    story.list(0, &items(&["old"]));
    assert_eq!(story.shown(), titles(Progress::Ready, &["one"]));
    story.update("b", &items(&["other"]));
    assert_eq!(story.shown(), titles(Progress::Ready, &["one"]));
    story.update("a", &items(&[]));
    assert_eq!(story.shown(), titles(Progress::Ready, &[]));
}

#[test]
fn a_list_that_fails_can_be_asked_for_again() {
    let mut story = Story::new(&both());
    story.grant(0);
    let failed = json!({ "agentId": "a", "items": [], "error": "not now" });
    story.answer(0, LIST, failed);
    assert_eq!(story.shown(), titles(Progress::Failed, &[]));
    story.act(Wish::Retry);
    assert_eq!(story.shown(), titles(Progress::Waiting, &[]));
    story.list(0, &items(&["one"]));
    assert_eq!(story.shown(), titles(Progress::Ready, &["one"]));
}

#[test]
fn an_old_daemon_has_no_list() {
    let mut story = Story::new(&json!({}));
    assert_eq!(story.shown(), titles(Progress::Failed, &[]));
    story.act(Wish::Retry);
    assert_eq!(story.shown(), titles(Progress::Failed, &[]));

    let mut story = Story::new(&json!({ "agentBackgroundWork": true }));
    story.grant(0);
    story.list(0, &items(&["one"]));
    let rows = story.work.shown().get("a").rows();
    assert!(!rows[0].item.can_stop);
}

#[test]
fn what_is_stopped_goes_when_the_daemon_agrees() {
    let mut story = Story::new(&both());
    story.grant(0);
    story.list(0, &items(&["one", "two"]));
    story.act(Wish::Stop(token("one")));
    let asked = story.rig.asked(0);
    assert_eq!(
        (&asked["itemId"], &asked["stopToken"]),
        (&json!("one"), &json!("one"))
    );
    assert_eq!(story.stopping()[0], (true, Some(Stopping::Asked)));
    story.update("a", &items(&["two"]));
    assert_eq!(
        story.stopping(),
        [(true, None), (false, Some(Stopping::Asked))]
    );
    story.answer(
        0,
        STOP,
        json!({ "agentId": "a", "itemId": "one", "error": null }),
    );
    assert_eq!(story.shown(), titles(Progress::Ready, &["two"]));

    story.act(Wish::Stop(token("two")));
    story.answer(
        0,
        STOP,
        json!({ "agentId": "a", "itemId": "two", "error": "no" }),
    );
    assert_eq!(story.stopping(), [(true, Some(Stopping::Failed))]);
    story.update("a", &items(&[]));
    assert_eq!(story.stopping(), [(false, Some(Stopping::Failed))]);
    story.act(Wish::Dismiss(token("two")));
    assert_eq!(story.stopping(), []);
}

#[test]
fn a_lost_connection_leaves_the_list_and_starts_anew() {
    let mut story = Story::new(&both());
    story.grant(0);
    story.list(0, &items(&["one"]));
    story.act(Wish::Stop(token("one")));
    story.rig.close(0, Some(1006), "");
    story.hear();
    assert_eq!(story.shown(), titles(Progress::Waiting, &["one"]));
    assert_eq!(story.stopping(), [(true, Some(Stopping::Failed))]);

    story.rig.advance(1_500);
    story.hear();
    story.connected(1, &both());
    story.grant(1);
    story.list(1, &items(&["two"]));
    let gone = titles(Progress::Ready, &["two", "one"]);
    assert_eq!(story.shown(), gone);
}

#[test]
fn another_agent_starts_without_anything() {
    let mut story = Story::new(&both());
    story.grant(0);
    story.list(0, &items(&["one"]));
    story.follow(&["b"]);
    assert!(story.work.shown().agents.keys().eq(["b"]));
    assert_eq!(story.shown(), titles(Progress::Waiting, &[]));
    story.grant(0);
    assert_eq!(story.rig.asked(0)["agentId"], "b");
}

#[test]
fn one_more_agent_changes_nothing_for_the_others() {
    let mut story = Story::new(&both());
    story.grant(0);
    story.list(0, &items(&["one"]));
    story.act(Wish::Stop(token("one")));

    story.follow(&["a", "b"]);
    assert_eq!(story.stopping(), [(true, Some(Stopping::Asked))]);
    assert_eq!(story.shown_of("b"), titles(Progress::Waiting, &[]));
    // The daemon tells of all agents already, so only the list of the new one is missing.
    let asked = story.rig.asked(0);
    assert_eq!(
        (&asked["type"], &asked["agentId"]),
        (&json!(LIST), &json!("b"))
    );
    story.update("b", &items(&["two"]));
    story.update("a", &items(&["one", "three"]));
    assert_eq!(story.shown_of("b"), titles(Progress::Ready, &["two"]));
    assert_eq!(story.shown(), titles(Progress::Ready, &["one", "three"]));

    story.follow(&["b"]);
    assert_eq!(story.shown(), titles(Progress::Waiting, &[]));
    assert_eq!(story.shown_of("b"), titles(Progress::Ready, &["two"]));
    story.follow(&[]);
    assert!(story.work.shown().agents.is_empty());
}

#[test]
fn every_agent_is_asked_for_once_nothing_can_be_missed() {
    let mut story = Story::new(&both());
    story.follow(&["a", "b"]);
    story.grant(0);
    story.update("a", &items(&["one"]));
    story.list(0, &items(&["two"]));
    assert_eq!(story.shown(), titles(Progress::Ready, &["one"]));
    assert_eq!(story.shown_of("b"), titles(Progress::Ready, &["two"]));
}
