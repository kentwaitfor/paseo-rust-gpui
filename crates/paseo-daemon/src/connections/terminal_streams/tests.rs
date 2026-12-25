use std::collections::VecDeque;
use std::time::Duration;

use paseo_protocol::SessionInboundMessage as Request;
use paseo_terminals::Reported;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::*;
use crate::adapters::files::TestFolder;
use crate::connections::lists::tests::daemon;
use crate::connections::outbox::{Inbox, Outgoing, Waiting};
use crate::connections::provider_requests::{Form, Old};
use crate::connections::requests;
use crate::connections::sessions::Session;

const LONG: Duration = Duration::from_secs(10);

fn new_form() -> Form {
    Form {
        replays: true,
        ..Form::default()
    }
}

fn old_form() -> Form {
    Form {
        old: Some(Old::default()),
        ..Form::default()
    }
}

struct Place {
    daemon: Arc<Daemon>,
    folder: TestFolder,
    workspace: String,
}

impl Place {
    async fn new() -> Self {
        let folder = TestFolder::new();
        let daemon = Arc::new(daemon(&folder).await);
        let cwd = folder.0.to_string_lossy().into_owned();
        let entry = daemon.workspaces.open(&cwd).await.unwrap();
        Self {
            daemon,
            folder,
            workspace: entry.workspace.workspace_id,
        }
    }

    fn cwd(&self) -> String {
        self.folder.0.to_string_lossy().into_owned()
    }

    fn client(&self, name: &str, form: Form) -> Client {
        let session = Session::of(name);
        let (outbox, inbox) = Outbox::new(&self.daemon.updates, session, form);
        Client {
            daemon: Arc::clone(&self.daemon),
            outbox,
            inbox,
            got: VecDeque::new(),
        }
    }

    /// Runs a script in a terminal of the workspace.
    async fn run(&self, client: &mut Client, script: &str) -> Value {
        let request = json!({"type": "create_terminal_request", "requestId": "c",
            "cwd": self.cwd(), "workspaceId": self.workspace,
            "command": "sh", "args": ["-c", script]});
        client.ask(request).await;
        let mut answer = client.message("create_terminal_response").await;
        assert_eq!(answer["error"], Value::Null);
        answer["terminal"].take()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Got {
    Message(Value),
    /// The kind, the slot and the rest.
    Frame(u8, u8, String),
}

struct Client {
    daemon: Arc<Daemon>,
    outbox: Outbox,
    inbox: Inbox,
    got: VecDeque<Got>,
}

impl Client {
    /// Does what a connection does with a message of its client.
    async fn ask(&self, request: Value) {
        self.begin(request).await.unwrap();
    }

    fn begin(&self, request: Value) -> JoinHandle<()> {
        let (daemon, outbox) = (Arc::clone(&self.daemon), self.outbox.clone());
        let text = json!({"type": "session", "message": request}).to_string();
        let request: Request = serde_json::from_value(request).unwrap();
        tokio::spawn(async move {
            if let Some(request) = requests::subscribe(request, &text, &outbox).await {
                requests::answer(&daemon, request, &text, &outbox).await;
            }
        })
    }

    async fn show(&mut self, terminal: &Value, restore: Value) -> Value {
        let mut request = json!({"type": "subscribe_terminal_request", "requestId": "s",
            "terminalId": terminal["id"]});
        if restore != Value::Null {
            request["restore"] = restore;
        }
        self.ask(request).await;
        self.message("subscribe_terminal_response").await
    }

    fn type_in(&self, slot: &Value, kind: u8, text: &str) {
        let slot = u8::try_from(slot.as_i64().unwrap()).unwrap();
        let frame = [&[kind, slot], text.as_bytes()].concat();
        let (slot, received) = read(&frame).unwrap();
        requests::typed(&self.daemon, slot, received, &self.outbox);
    }

    async fn next(&mut self) -> Got {
        while self.got.is_empty() {
            let outgoing = tokio::time::timeout(LONG, self.inbox.queue.recv());
            let outgoing = outgoing.await.expect("nothing comes").unwrap();
            self.take(outgoing).await;
        }
        self.got.pop_front().unwrap()
    }

    /// Receives as slowly as a client can: everything that comes still counts as waiting. Ends
    /// with a second screen, or once the output ends with `text`.
    async fn fall_behind(&mut self, waiting: &mut Vec<Waiting<Vec<u8>>>, text: &str) {
        loop {
            let frames = self.got.iter().rev();
            let frames = frames.filter_map(|got| match got {
                Got::Frame(kind, _, text) => Some((*kind, text)),
                Got::Message(_) => None,
            });
            let end = frames.clone().flat_map(|(_, text)| text.bytes().rev());
            let is_there = end.take(text.len()).eq(text.bytes().rev());
            if is_there || frames.filter(|(kind, _)| *kind == 6).count() > 1 {
                return;
            }
            let outgoing = tokio::time::timeout(LONG, self.inbox.queue.recv());
            match outgoing.await.expect("nothing comes").unwrap() {
                Outgoing::Frame(mut frame) => {
                    self.frame(frame.take());
                    waiting.push(frame);
                }
                other => self.take(other).await,
            }
        }
    }

    fn frame(&mut self, frame: Vec<u8>) {
        let text = String::from_utf8(frame[2..].to_vec()).unwrap();
        self.got.push_back(Got::Frame(frame[0], frame[1], text));
    }

    async fn take(&mut self, outgoing: Outgoing) {
        let message = |frame| {
            let frame = self.outbox.fit(frame).unwrap();
            Got::Message(serde_json::to_value(frame).unwrap()["message"].take())
        };
        match outgoing {
            Outgoing::Text(mut text) => {
                let mut frame: Value = serde_json::from_str(&text.take()).unwrap();
                self.got.push_back(Got::Message(frame["message"].take()));
            }
            Outgoing::Frame(mut frame) => self.frame(frame.take()),
            Outgoing::Page(_) => panic!("no conversation was asked for"),
            Outgoing::Update(update) => {
                let frames = self.outbox.messages(&update, &self.daemon).await;
                self.got.extend(frames.into_iter().map(message));
            }
            Outgoing::List(list, text) => {
                let answer = requests::list(&self.daemon, *list, &text, &self.outbox).await;
                self.got.extend(answer.map(message));
            }
            Outgoing::Bytes(..) => panic!("no file was asked for"),
        }
    }

    /// The next message of this type. What came before it is left out.
    async fn message(&mut self, kind: &str) -> Value {
        loop {
            if let Got::Message(mut message) = self.next().await
                && message["type"] == kind
            {
                return message["payload"].take();
            }
        }
    }

    /// What the terminal showed until there was `text`, with the kinds of the frames.
    async fn until(&mut self, text: &str) -> (Vec<u8>, String) {
        let (mut kinds, mut shown) = (vec![], String::new());
        while !shown.contains(text) {
            if let Got::Frame(kind, _, part) = self.next().await {
                kinds.push(kind);
                shown.push_str(&part);
            }
        }
        (kinds, shown)
    }

    /// Everything that comes before the terminal ends.
    async fn until_end(&mut self) -> (Vec<u8>, String, Value) {
        let (mut kinds, mut shown) = (vec![], String::new());
        loop {
            match self.next().await {
                Got::Frame(kind, _, part) => {
                    kinds.push(kind);
                    shown.push_str(&part);
                }
                Got::Message(mut message) if message["type"] == "terminal_stream_exit" => {
                    return (kinds, shown, message["payload"].take());
                }
                Got::Message(_) => {}
            }
        }
    }

    /// Whether nothing about a terminal comes any more.
    async fn is_quiet(&mut self) -> bool {
        tokio::time::sleep(Duration::from_millis(100)).await;
        while let Ok(outgoing) = self.inbox.queue.try_recv() {
            self.take(outgoing).await;
        }
        !self.got.drain(..).any(|got| matches!(got, Got::Frame(..)))
    }

    async fn lines(&mut self, terminal: &Value) -> Vec<String> {
        self.ask(json!({"type": "capture_terminal_request", "requestId": "z",
            "terminalId": terminal["id"]}))
            .await;
        let answer = self.message("capture_terminal_response").await;
        serde_json::from_value(answer["lines"].clone()).unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_sees_the_screen_and_then_what_comes() {
    let place = Place::new().await;
    let mut client = place.client("c", new_form());
    let terminal = place
        .run(&mut client, "printf before; read line; echo \"<$line>\"")
        .await;
    let cwd = place.cwd();
    let expected = json!({"id": terminal["id"], "name": "Terminal 1", "cwd": cwd,
        "workspaceId": place.workspace, "title": terminal["title"], "activity": null});
    assert_eq!(terminal, expected);

    let seat = client.show(&terminal, Value::Null).await;
    assert_eq!(seat["terminalId"], terminal["id"]);
    assert!(seat["subscriptionId"].is_string());
    let first = client.next().await;
    let Got::Frame(6, 0, facts) = first else {
        panic!("{first:?}")
    };
    let facts: Value = serde_json::from_str(&facts).unwrap();
    let expected = json!({"rows": 24, "cols": 80, "retainedHistoryLines": 0});
    assert_eq!(facts, expected);
    client.until("before").await;
    client.type_in(&seat["slot"], 2, "typed\r");
    let (kinds, shown, exit) = client.until_end().await;
    assert!(shown.contains("<typed>"), "{shown}");
    assert_eq!(kinds[0], 8);
    assert!(kinds[1..].iter().all(|kind| *kind == 1));
    let expected = json!({"terminalId": terminal["id"], "subscriptionId": seat["subscriptionId"]});
    assert_eq!(exit, expected);
    assert_eq!(client.outbox.followed_terminals(), (0, 0));

    let gone = client.show(&terminal, Value::Null).await;
    let expected = json!({"terminalId": terminal["id"], "requestId": "s",
        "error": "Terminal not found"});
    assert_eq!(gone, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn clients_get_as_much_of_the_history_as_they_ask_for() {
    let place = Place::new().await;
    let mut maker = place.client("maker", new_form());
    let script = "for i in $(seq 1 1000); do echo \"line $i.\"; done; printf ready; sleep 60";
    let terminal = place.run(&mut maker, script).await;
    maker.show(&terminal, Value::Null).await;
    maker.until("ready").await;
    // The screen has 23 lines and the one with "ready".
    let first = |shown: &str| {
        let line = shown.split("line ").nth(1).unwrap();
        line.split('.').next().unwrap().parse::<usize>().unwrap()
    };
    let (pieces, whole) = (new_form(), Form::default());
    for (form, restore, expected) in [
        (pieces, Value::Null, 1),
        (pieces, json!({"mode": "full-snapshot"}), 1),
        (
            pieces,
            json!({"mode": "full-snapshot", "scrollbackLines": 10}),
            968,
        ),
        (
            whole,
            json!({"mode": "full-snapshot", "scrollbackLines": 10}),
            1,
        ),
        (pieces, json!({"mode": "visible-snapshot"}), 778),
        (
            pieces,
            json!({"mode": "visible-snapshot", "scrollbackLines": 800}),
            178,
        ),
        (
            whole,
            json!({"mode": "visible-snapshot", "scrollbackLines": 800}),
            478,
        ),
        (
            whole,
            json!({"mode": "visible-snapshot", "scrollbackLines": 0}),
            978,
        ),
    ] {
        let mut client = place.client("c", form);
        let slot = client.show(&terminal, restore.clone()).await["slot"].clone();
        let (kinds, shown) = client.until("ready").await;
        assert_eq!(first(&shown), expected, "{restore}");
        match form.replays {
            true => assert_eq!(kinds[..2], [6, 7]),
            false => assert_eq!(kinds, [5]),
        }
        assert_eq!(slot, 0);
    }
    let mut client = place.client("c", pieces);
    client.show(&terminal, json!({"mode": "live"})).await;
    assert!(client.is_quiet().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_leaves_gets_nothing_more() {
    let place = Place::new().await;
    let mut modern = place.client("modern", new_form());
    let mut old = place.client("old", old_form());
    let script = "while read line; do echo \"<$line>\"; done";
    let terminal = place.run(&mut modern, script).await;
    let seat = modern.show(&terminal, Value::Null).await;
    // An old client has only one of a terminal.
    let first = old.show(&terminal, Value::Null).await;
    let second = old.show(&terminal, Value::Null).await;
    assert_eq!((&first["slot"], &second["slot"]), (&json!(0), &json!(1)));
    assert_eq!(second["subscriptionId"], Value::Null);
    assert_eq!(old.outbox.followed_terminals(), (0, 1));

    let leave = json!({"type": "unsubscribe_terminal_request", "terminalId": terminal["id"]});
    modern.ask(leave.clone()).await;
    modern.type_in(&seat["slot"], 2, "one\r");
    modern.until("<one>").await;
    old.until("<one>").await;
    old.ask(leave).await;
    modern
        .ask(
            json!({"type": "subscription.release.request", "requestId": "r",
        "subscriptionId": seat["subscriptionId"]}),
        )
        .await;
    modern.message("subscription.release.response").await;
    old.ask(
        json!({"type": "terminal_input", "terminalId": terminal["id"],
        "message": {"type": "input", "data": "two\r"}}),
    )
    .await;
    let mut other = place.client("other", new_form());
    other.show(&terminal, Value::Null).await;
    other.until("<two>").await;
    assert!(modern.is_quiet().await && old.is_quiet().await);
    other.is_quiet().await;
    // What it types goes nowhere, because the slot is free.
    modern.type_in(&seat["slot"], 2, "three\r");
    assert!(other.is_quiet().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_is_behind_gets_the_screen_instead() {
    let place = Place::new().await;
    let mut client = place.client("c", new_form());
    // The program waits after each part. If it wrote everything at once and the daemon were too slow
    // for that, the worker of the terminals would break off the connection, as Paseo's does.
    let script = "for part in 0 1 2 3 4 5; do read line; \
        for i in $(seq $((part * 50000 + 1)) $((part * 50000 + 50000))); do \
        echo \"a rather long line $i\"; done; printf last; done; read line; printf more";
    let terminal = place.run(&mut client, script).await;
    let seat = client.show(&terminal, Value::Null).await;
    let mut other = place.client("other", new_form());
    let mut waiting = vec![];
    for part in 1..=6 {
        client.type_in(&seat["slot"], 2, "\r");
        let line = format!("a rather long line {}", part * 50_000);
        let end = [&line, "last"];
        while !other
            .lines(&terminal)
            .await
            .windows(2)
            .any(|lines| lines == end)
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        client
            .fall_behind(&mut waiting, &format!("{line}\r\nlast"))
            .await;
    }
    let all = 300_000 * "a rather long line 300000\r\n".len();
    assert!(all > BEHIND);
    drop(waiting);
    client.type_in(&seat["slot"], 2, "\r");
    let (kinds, shown, _) = client.until_end().await;
    assert!(shown.len() < all, "{}", shown.len());
    let screens = kinds.iter().filter(|kind| **kind == 6).count();
    assert!(screens > 1);
    // It is up to date at the end. The last screen can stop anywhere, and then codes follow it.
    let without_codes: String = shown
        .split("\x1b[")
        .map(|part| part.trim_start_matches(|c: char| !c.is_ascii_alphabetic()))
        .enumerate()
        .map(|(index, part)| if index == 0 { part } else { &part[1..] })
        .collect();
    let end = &without_codes[without_codes.len() - 100..];
    assert!(
        end.ends_with("a rather long line 300000\r\nlast\r\nmore"),
        "{end:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_has_the_size_of_the_client_that_used_it_last() {
    let place = Place::new().await;
    let mut one = place.client("one", new_form());
    let two = place.client("two", new_form());
    let mut old = place.client("old", old_form());
    let terminal = place.run(&mut one, "sleep 60").await;
    let slot = one.show(&terminal, Value::Null).await["slot"].clone();
    let resize = |rows: u16, intent: Value| {
        let mut message = json!({"type": "resize", "rows": rows, "cols": 100});
        if intent != Value::Null {
            message["intent"] = intent;
        }
        json!({"type": "terminal_input", "terminalId": terminal["id"], "message": message})
    };
    let rows = async |client: &mut Client| client.lines(&terminal).await.len();
    two.ask(resize(30, json!("update"))).await;
    assert_eq!(rows(&mut one).await, 24);
    one.type_in(&slot, 3, r#"{"rows":31,"cols":100,"intent":"claim"}"#);
    assert_eq!(rows(&mut one).await, 31);
    two.ask(resize(32, json!("update"))).await;
    assert_eq!(rows(&mut one).await, 31);
    // It has the same size, so only the owner changes.
    two.ask(resize(31, Value::Null)).await;
    one.type_in(&slot, 3, r#"{"rows":33,"cols":100,"intent":"update"}"#);
    assert_eq!(rows(&mut one).await, 31);
    two.ask(resize(34, json!("update"))).await;
    assert_eq!(rows(&mut one).await, 34);

    let restore = json!({"mode": "live", "size": {"rows": 40, "cols": 100}});
    one.show(&terminal, restore.clone()).await;
    assert_eq!(rows(&mut one).await, 34);
    old.show(&terminal, restore).await;
    assert_eq!(rows(&mut one).await, 40);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_killed_terminal_ends_first_for_the_client_that_kills_it() {
    let place = Place::new().await;
    let mut client = place.client("c", new_form());
    let mut other = place.client("other", new_form());
    // It does not listen when it is asked to end.
    let script = "trap '' HUP; echo ready; while :; do sleep 1; done";
    let terminal = place.run(&mut client, script).await;
    client.show(&terminal, Value::Null).await;
    client.until("ready").await;
    other.show(&terminal, Value::Null).await;
    other.until("ready").await;
    let kill = |id: &str| json!({"type": "kill_terminal_request", "requestId": id, "terminalId": terminal["id"]});
    let started = Instant::now();
    client.begin(kill("k"));
    client.until_end().await;
    assert!(started.elapsed() < Duration::from_secs(1));
    other.until_end().await;
    assert!(started.elapsed() >= Duration::from_secs(2));
    let answer = client.message("kill_terminal_response").await;
    assert_eq!(answer["success"], true);
    // It counts as a success also when there is nothing to kill.
    client.ask(kill("again")).await;
    let answer = client.message("kill_terminal_response").await;
    assert_eq!(answer["success"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_of_terminals_follow_what_happens() {
    let place = Place::new().await;
    let cwd = place.cwd();
    let below = format!("{cwd}/below");
    std::fs::create_dir(&below).unwrap();
    let mut client = place.client("c", new_form());
    let follow = |cwd: Option<&str>, workspace: Option<&str>| {
        let mut request = json!({"type": "subscribe_terminals_request", "requestId": "l"});
        if let Some(cwd) = cwd {
            request["cwd"] = cwd.into();
        }
        if let Some(workspace) = workspace {
            request["workspaceId"] = workspace.into();
        }
        request
    };
    client.ask(follow(Some(&cwd), None)).await;
    let first = client.message("terminals_changed").await;
    let expected = json!({"cwd": cwd, "requestId": "l", "terminals": [],
        "subscriptionId": first["subscriptionId"]});
    assert_eq!(first, expected);

    // One in a folder of the workspace shows there too.
    client
        .ask(
            json!({"type": "create_terminal_request", "requestId": "c", "cwd": below,
        "command": "sh", "args": ["-c", "read line"], "name": "Mine"}),
        )
        .await;
    let changed = client.message("terminals_changed").await;
    assert_eq!(changed["subscriptionId"], first["subscriptionId"]);
    assert_eq!(changed.get("requestId"), None);
    let one = &changed["terminals"][0];
    let expected = json!({"id": one["id"], "name": "Mine", "workspaceId": place.workspace,
        "title": "sh -c read line", "activity": null, "createdAt": one["createdAt"],
        "isScript": false});
    assert_eq!(*one, expected);

    client
        .ask(json!({"type": "terminal.rename.request", "requestId": "n",
        "terminalId": one["id"], "title": " Better "}))
        .await;
    let answer = client.message("terminal.rename.response").await;
    let expected = json!({"requestId": "n", "success": true, "error": null});
    assert_eq!(answer, expected);
    let mut old = place.client("old", old_form());
    old.ask(follow(None, Some(&place.workspace))).await;
    let all = old.message("terminals_changed").await;
    assert_eq!(all.get("subscriptionId"), None);
    assert_eq!(all.get("workspaceId"), None);
    let item = &all["terminals"][0];
    assert_eq!(
        (&item["cwd"], &item["title"]),
        (&json!(below), &json!("Better"))
    );

    old.ask(json!({"type": "unsubscribe_terminals_request", "workspaceId": place.workspace}))
        .await;
    old.ask(
        json!({"type": "close_items_request", "requestId": "x", "agentIds": [],
        "terminalIds": [one["id"]]}),
    )
    .await;
    let closed = old.message("close_items_response").await;
    let expected = json!([{"terminalId": one["id"], "success": true}]);
    assert_eq!(closed["terminals"], expected);
    assert_eq!(old.outbox.followed_terminals(), (0, 0));
    client.message("terminals_changed").await;
    old.ask(json!({"type": "list_terminals_request", "requestId": "a", "cwd": cwd}))
        .await;
    let listed = old.message("list_terminals_response").await;
    let expected = json!({"cwd": cwd, "terminals": [], "requestId": "a"});
    assert_eq!(listed, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn old_clients_hear_of_the_terminals_in_their_lists() {
    let place = Place::new().await;
    let mut new = place.client("new", new_form());
    let mut near = place.client("near", old_form());
    let mut far = place.client("far", old_form());
    let _screens = [&new, &near, &far].map(|client| place.daemon.screens.open(&client.outbox));
    let look = |at: &str| {
        json!({"type": "client_heartbeat", "deviceType": "web", "focusedAgentId": null,
            "lastActivityAt": at, "appVisible": true})
    };
    let now = jiff::Timestamp::now();
    let before = now - jiff::SignedDuration::from_secs(9);
    near.ask(look(&before.to_string())).await;
    far.ask(look(&now.to_string())).await;
    for (client, workspace) in [(&mut near, &*place.workspace), (&mut far, "other")] {
        let follow = json!({"type": "subscribe_terminals_request", "workspaceId": workspace});
        client.ask(follow).await;
        client.message("terminals_changed").await;
    }

    let script = "echo \"<$PASEO_ACTIVITY_TOKEN>\"; sleep 60";
    let terminal = place.run(&mut new, script).await;
    new.show(&terminal, Value::Null).await;
    let (_, shown) = new.until(">").await;
    let (_, token) = shown.split_once('<').unwrap();
    let (token, _) = token.split_once('>').unwrap();
    let id = Id::new(terminal["id"].as_str().unwrap());
    let terminals = &place.daemon.terminals;
    let guessed = terminals.report(&id, "guess", Reported::Attention).await;
    assert!(!guessed.unwrap());
    let told = terminals.report(&id, token, Reported::Attention).await;
    assert!(told.unwrap());
    let notice = near.message("terminal_attention_required").await;
    let expected = json!({"serverId": "s", "terminalId": terminal["id"], "cwd": place.cwd(),
        "workspaceId": place.workspace, "reason": "needs_input", "title": "Terminal needs input",
        "body": "Terminal 1", "shouldNotify": true});
    assert_eq!(notice, expected);
    // The new client did not ask for them, and the list of the other one is about something else.
    terminals.kill(&id);
    near.message("terminals_changed").await;
    for client in [&mut new, &mut far] {
        while let Ok(outgoing) = client.inbox.queue.try_recv() {
            client.take(outgoing).await;
        }
        let is_notice = |got: &Got| match got {
            Got::Message(message) => message["type"] == "terminal_attention_required",
            Got::Frame(..) => false,
        };
        assert!(!client.got.iter().any(is_notice));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_requests_get_the_words_of_paseo() {
    let place = Place::new().await;
    let mut client = place.client("c", new_form());
    let create = |field: &str, value: &str| {
        let mut request = json!({"type": "create_terminal_request", "requestId": "c",
            "cwd": place.cwd()});
        request[field] = value.into();
        request
    };
    for (request, error) in [
        (
            create("agentId", "a"),
            "Agent-backed terminals are no longer supported for agent a",
        ),
        (create("cwd", "/elsewhere"), "workspaceId is required"),
        (
            create("workspaceId", "w"),
            "Workspace w is not active or does not exist",
        ),
        (
            create("command", "no-such-program"),
            "no-such-program: command not found",
        ),
    ] {
        client.ask(request).await;
        let answer = client.message("create_terminal_response").await;
        let expected = json!({"terminal": null, "error": error, "requestId": "c"});
        assert_eq!(answer, expected);
    }
    let long = "x".repeat(201);
    for (title, error) in [
        (" ", "Title is required"),
        (&*long, "Title is too long"),
        ("fine", "Terminal not found"),
    ] {
        client
            .ask(json!({"type": "terminal.rename.request", "requestId": "n",
            "terminalId": "t", "title": title}))
            .await;
        let answer = client.message("terminal.rename.response").await;
        assert_eq!(
            (&answer["success"], &answer["error"]),
            (&json!(false), &json!(error))
        );
    }
    for kind in ["subscribe_terminals_request", "list_terminals_request"] {
        client
            .ask(json!({"type": kind, "requestId": "l", "cwd": "here"}))
            .await;
        let error = client.message("rpc_error").await;
        assert_eq!(error["code"], "handler_error");
        assert_eq!(error["error"], "Request failed: cwd must be absolute path");
    }
    assert_eq!(
        client.lines(&json!({"id": "t"})).await,
        Vec::<String>::new()
    );
}
