//! What a view of changes asks a daemon, and what it shows of the answers.

use std::sync::Arc;
use std::time::Duration;

use paseo_changes::{Changes, Checkout, Comparison, Diff, Git, WatchId, Wish};
use paseo_client::connection::SocketId;
use paseo_client::frames::Frame;
use paseo_client::hello::{ClientId, Introduction};
use paseo_client::time::Moment;
use paseo_client::{Connection, Effect, Settings};
use paseo_protocol::WSClientType;
use serde_json::{Value, json};

struct Daemon {
    connection: Connection,
    changes: Changes,
    now: Moment,
    socket: Option<SocketId>,
    sent: Vec<Value>,
}

const NEW: [&str; 2] = ["diffSubscription", "checkoutDiffAll"];

impl Daemon {
    fn new(features: &[&str]) -> Self {
        let client = ClientId::new("test").unwrap();
        let mut ids = 0;
        let settings = Settings::new(
            "ws://daemon.example/ws".parse().unwrap(),
            Introduction::new(client, WSClientType::Cli),
            move || {
                ids += 1;
                format!("q{ids}")
            },
        );
        let mut this = Self {
            connection: Connection::new(settings),
            changes: Changes::default(),
            now: Moment {
                steady: Duration::ZERO,
                wall: Duration::from_secs(1000),
            },
            socket: None,
            sent: vec![],
        };
        this.connection.connect(this.now);
        this.welcome(features);
        this
    }

    fn welcome(&mut self, features: &[&str]) {
        self.settle();
        let mut all = json!({ "ownedSubscriptions": true });
        for feature in features {
            all[*feature] = true.into();
        }
        self.connection.opened(self.socket.unwrap());
        self.say(&json!({
            "type": "status",
            "payload": {
                "status": "server_info", "serverId": "srv", "hostname": null, "version": null,
                "features": all,
            },
        }));
    }

    fn settle(&mut self) {
        while let Some(effect) = self.connection.next_effect() {
            match self.changes.hear(self.now, &mut self.connection, effect) {
                Some(Effect::Open(socket)) => self.socket = Some(socket),
                Some(Effect::Send(_, Frame::Text(json))) => {
                    let message: Value = serde_json::from_str(&json).unwrap();
                    if message["type"] == "session" {
                        self.sent.push(message["message"].clone());
                    }
                }
                _ => {}
            }
        }
    }

    fn receive(&mut self, frame: Frame) {
        let socket = self.socket.unwrap();
        self.connection.received(self.now, socket, frame);
        self.settle();
    }

    fn say(&mut self, message: &Value) {
        let json = json!({ "type": "session", "message": message }).to_string();
        self.receive(Frame::Text(json));
    }

    /// Loses the connection, and comes back.
    fn restart(&mut self, features: &[&str]) {
        let socket = self.socket.take().unwrap();
        self.connection.closed(self.now, socket, Some(1006), "");
        self.settle();
        self.now.steady += Duration::from_secs(60);
        self.connection.tick(self.now);
        self.sent.clear();
        self.welcome(features);
    }

    fn watch(&mut self, wish: Wish) -> WatchId {
        let id = self.changes.watch(self.now, &mut self.connection, wish);
        self.settle();
        id
    }

    fn set(&mut self, id: WatchId, wish: Wish) {
        self.changes.set(self.now, &mut self.connection, id, wish);
        self.settle();
    }

    fn check(&mut self, checkout: Checkout) {
        let connection = &mut self.connection;
        self.changes
            .set_checkout(self.now, connection, "/work/", checkout);
        self.settle();
    }

    fn shown(&self, id: WatchId) -> Diff {
        self.changes.shown(&self.connection, id)
    }

    /// What was asked since the last time, without IDs.
    fn asked(&mut self) -> Vec<Value> {
        let mut sent = std::mem::take(&mut self.sent);
        for message in &mut sent {
            message.as_object_mut().unwrap().remove("requestId");
        }
        sent
    }

    /// Grants the last request.
    fn grant(&mut self, name: &str, slot: u8) {
        let request = self.sent.last().expect("a request")["requestId"].clone();
        self.say(&json!({
            "type": "diff.subscribe.response",
            "payload": { "requestId": request, "subscriptionId": name, "slot": slot, "error": null },
        }));
    }

    /// The daemon sends a file for each number, with so many additions.
    fn commit(&mut self, slot: u8, revision: u8, files: &[(&str, u8)]) {
        self.begin(slot, revision, files);
        self.receive(Frame::Binary(vec![0x42, slot, 1, revision, 0, 0, 0, 0]));
    }

    fn begin(&mut self, slot: u8, revision: u8, files: &[(&str, u8)]) {
        let count = u8::try_from(files.len()).unwrap();
        let mut bytes = vec![0x40, slot, 1, revision, 0, 0, 0, 0, count];
        for (path, additions) in files {
            bytes.push(u8::try_from(path.len()).unwrap());
            bytes.extend(path.as_bytes());
            // Binary, because that needs no lines.
            bytes.extend([0, 1, 1, *additions, 0, 0]);
        }
        self.receive(Frame::Binary(bytes));
    }
}

fn wish(comparison: Comparison) -> Wish {
    Wish {
        folder: "/work".into(),
        comparison,
        ignores_spaces: false,
        is_active: true,
    }
}

fn git() -> Checkout {
    Checkout {
        git: Some(Git {
            base: Some("main".into()),
            comparison_base: Some(" refs/heads/main ".into()),
            ..Git::default()
        }),
        error: None,
    }
}

fn paths(diff: &Diff) -> Vec<&str> {
    let (Diff::Loading(files) | Diff::Files { files, .. }) = diff else {
        panic!("{diff:?}");
    };
    files.iter().map(|file| &*file.path).collect()
}

#[track_caller]
fn assert_fails(diff: &Diff, message: &str) {
    match diff {
        Diff::Failed(problem) => assert_eq!(problem.message, message),
        other => panic!("{other:?}"),
    }
}

#[test]
fn it_asks_once_it_knows_the_folder() {
    let mut daemon = Daemon::new(&NEW);
    let view = daemon.watch(wish(Comparison::Uncommitted));
    assert_eq!(daemon.asked(), [] as [Value; 0]);
    assert_eq!(daemon.shown(view), Diff::Loading(vec![]));
    daemon.check(git());
    let subscribe = |base: &str, head: Value, merges: bool| {
        json!({
            "type": "diff.subscribe.request", "cwd": "/work", "base": { "kind": "rev", "rev": base },
            "head": head, "mergeBase": merges, "ignoreWhitespace": false,
        })
    };
    let now = json!({ "kind": "worktree" });
    assert_eq!(daemon.asked(), [subscribe("HEAD", now.clone(), false)]);
    // The daemon's name for the first is not known yet, so it cannot be ended.
    daemon.set(view, wish(Comparison::Base));
    let head = json!({ "kind": "rev", "rev": "HEAD" });
    assert_eq!(daemon.asked(), [subscribe("refs/heads/main", head, true)]);
    daemon.set(view, wish(Comparison::All));
    assert_eq!(daemon.asked(), [subscribe("refs/heads/main", now, true)]);
}

#[test]
fn nothing_is_asked_that_nobody_sees_or_that_is_not_in_git() {
    let mut daemon = Daemon::new(&NEW);
    daemon.watch(Wish {
        is_active: false,
        ..wish(Comparison::All)
    });
    daemon.check(git());
    assert_eq!(daemon.asked(), [] as [Value; 0]);
    let view = daemon.watch(wish(Comparison::All));
    daemon.asked();
    daemon.check(Checkout::default());
    assert_eq!(daemon.shown(view), Diff::Loading(vec![]));
}

#[test]
fn it_shows_revisions_in_the_order_of_the_tree() {
    let mut daemon = Daemon::new(&NEW);
    daemon.check(git());
    let view = daemon.watch(wish(Comparison::All));
    daemon.grant("one", 3);
    // Another subscription's.
    daemon.commit(4, 1, &[("wrong", 1)]);
    daemon.begin(3, 1, &[("a", 1), ("b/c", 2)]);
    assert!(matches!(daemon.shown(view), Diff::Loading(_)));
    assert_eq!(paths(&daemon.shown(view)), ["b/c", "a"]);
    daemon.commit(3, 1, &[("a", 1), ("b/c", 2)]);
    let first = daemon.shown(view);
    assert_eq!(paths(&first), ["b/c", "a"]);
    assert!(daemon.changes.take_changed());
    daemon.commit(3, 2, &[("a", 9), ("b/c", 2)]);
    let (Diff::Files { files: old, .. }, Diff::Files { files: new, .. }) =
        (first, daemon.shown(view))
    else {
        panic!("not loaded");
    };
    assert!(Arc::ptr_eq(&old[0], &new[0]));
    assert_eq!(new[1].additions, 9);
    // The same once more is no news.
    daemon.changes.take_changed();
    daemon.commit(3, 3, &[("a", 9), ("b/c", 2)]);
    assert!(!daemon.changes.take_changed());
}

#[test]
fn what_it_showed_stays_until_there_is_something_new() {
    let mut daemon = Daemon::new(&NEW);
    daemon.check(git());
    let view = daemon.watch(wish(Comparison::All));
    daemon.grant("one", 3);
    daemon.commit(3, 1, &[("a", 1)]);
    // Another comparison and back again.
    daemon.set(view, wish(Comparison::Uncommitted));
    assert_eq!(paths(&daemon.shown(view)), [] as [&str; 0]);
    daemon.set(view, wish(Comparison::All));
    assert_eq!(paths(&daemon.shown(view)), ["a"]);
    // A lost connection.
    daemon.restart(&NEW);
    assert_eq!(paths(&daemon.shown(view)), ["a"]);
    assert_eq!(daemon.sent.len(), 1);
    daemon.grant("two", 0);
    daemon.begin(0, 1, &[("b", 1)]);
    assert_eq!(paths(&daemon.shown(view)), ["a"]);
    daemon.commit(0, 1, &[("b", 1)]);
    assert_eq!(paths(&daemon.shown(view)), ["b"]);
}

#[test]
fn views_of_the_same_share_one_subscription() {
    let mut daemon = Daemon::new(&NEW);
    daemon.check(git());
    let one = daemon.watch(wish(Comparison::All));
    daemon.grant("one", 3);
    daemon.asked();
    let two = daemon.watch(wish(Comparison::All));
    daemon
        .changes
        .unwatch(daemon.now, &mut daemon.connection, one);
    daemon.settle();
    assert_eq!(daemon.asked(), [] as [Value; 0]);
    daemon
        .changes
        .unwatch(daemon.now, &mut daemon.connection, two);
    daemon.settle();
    assert_eq!(daemon.asked().len(), 1);
}

#[test]
fn it_says_what_cannot_be_compared() {
    let mut daemon = Daemon::new(&["diffSubscription"]);
    let view = daemon.watch(wish(Comparison::All));
    assert_fails(&daemon.shown(view), "Update the host to view All changes");
    let mut without = git();
    without.git.as_mut().unwrap().comparison_base = None;
    daemon.check(without);
    daemon.set(view, wish(Comparison::Base));
    let unavailable = "Comparison base is unavailable. Select Uncommitted to view pending changes.";
    assert_fails(&daemon.shown(view), unavailable);
    assert_eq!(daemon.asked(), [] as [Value; 0]);
}

#[test]
fn after_an_error_it_asks_again_in_the_next_connection() {
    let mut daemon = Daemon::new(&NEW);
    daemon.check(git());
    let view = daemon.watch(wish(Comparison::All));
    daemon.grant("one", 3);
    daemon.asked();
    daemon.receive(Frame::Binary(vec![0x40, 3, 2, 1]));
    assert_fails(&daemon.shown(view), "Unknown diff version");
    assert_eq!(daemon.asked().len(), 1);
    daemon.commit(3, 2, &[("a", 1)]);
    assert_fails(&daemon.shown(view), "Unknown diff version");
    daemon.restart(&NEW);
    daemon.grant("two", 5);
    daemon.commit(5, 1, &[("a", 1)]);
    assert_eq!(paths(&daemon.shown(view)), ["a"]);
}

#[test]
fn an_older_daemon_sends_all_in_one_message() {
    let mut daemon = Daemon::new(&["checkoutDiffAll"]);
    daemon.check(git());
    let view = daemon.watch(wish(Comparison::All));
    let request = daemon.sent[0]["requestId"].clone();
    let mut asked = daemon.asked();
    asked[0].as_object_mut().unwrap().remove("subscriptionId");
    let compare = json!({ "mode": "all", "baseRef": "main", "ignoreWhitespace": false });
    let expected =
        json!({ "type": "subscribe_checkout_diff_request", "cwd": "/work", "compare": compare });
    assert_eq!(asked, [expected]);
    let file = |path: &str| {
        let line = json!({
            "type": "add", "content": "é1",
            "tokens": [{ "text": "é", "style": "string" }, { "text": "1", "style": null }],
        });
        json!({
            "path": path, "isNew": true, "isDeleted": false, "additions": 1, "deletions": 0,
            "hunks": [{ "oldStart": 0, "oldCount": 0, "newStart": 1, "newCount": 1, "lines": [line] }],
        })
    };
    daemon.say(&json!({
        "type": "subscribe_checkout_diff_response",
        "payload": {
            "requestId": request, "subscriptionId": "s", "cwd": "/work", "files": [file("a")],
            "error": null,
        },
    }));
    assert_eq!(paths(&daemon.shown(view)), ["a"]);
    daemon.say(&json!({
        "type": "checkout_diff_update",
        "payload": {
            "subscriptionId": "s", "cwd": "/work", "files": [file("a"), file("b/c")],
            "error": null, "diffTooLarge": true,
        },
    }));
    let diff = daemon.shown(view);
    assert_eq!(paths(&diff), ["b/c", "a"]);
    assert!(matches!(
        diff,
        Diff::Files {
            is_too_large: true,
            ..
        }
    ));
    // The daemon is updated.
    daemon.restart(&NEW);
    assert_eq!(
        daemon.sent.last().unwrap()["type"],
        "diff.subscribe.request"
    );
    let error = json!({ "code": "NOT_GIT_REPO", "message": "Not a repository" });
    let request = daemon.sent.last().unwrap()["requestId"].clone();
    daemon.say(&json!({
        "type": "diff.subscribe.response",
        "payload": { "requestId": request, "subscriptionId": "t", "slot": 0, "error": error },
    }));
    assert_fails(&daemon.shown(view), "Not a repository");
}
