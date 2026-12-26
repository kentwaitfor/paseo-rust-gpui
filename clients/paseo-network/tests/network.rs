//! What a client makes of a network that misbehaves, over real sockets on this machine.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use paseo_client::address::Address;
use paseo_client::connection::State;
use paseo_client::creation::{NewAgent, NewWorkspace};
use paseo_client::files::ReadFile;
use paseo_client::files::download::NotDownloaded;
use paseo_client::hello::{ClientId, Introduction};
use paseo_client::presence::Focus;
use paseo_client::prompts::Draft;
use paseo_client::{Failure, Settings};
use paseo_network::{Client, FollowedSubagents, News};
use paseo_protocol::{CreationSnapshotWorkspace, WSClientType};
use paseo_usage::list::Wanted;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UnixListener};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::{WebSocketStream, accept_async};

const PATIENCE: Duration = Duration::from_secs(20);

static NEXT_SOCKET: AtomicU32 = AtomicU32::new(0);

fn client(port: u16) -> Client {
    let introduction = Introduction::new(ClientId::new("test").unwrap(), WSClientType::Cli);
    let address = format!("ws://127.0.0.1:{port}/ws").parse().unwrap();
    let mut settings = Settings::new(address, introduction, || "q".into());
    settings.retry.first = Duration::from_millis(1);
    let client = Client::start_with(settings);
    client.set_reconnects(false);
    client
}

async fn listener() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

async fn accept(listener: &TcpListener) -> WebSocketStream<TcpStream> {
    let (stream, _) = listener.accept().await.unwrap();
    accept_async(stream).await.unwrap()
}

/// Takes the client in after its hello.
async fn welcome(listener: &TcpListener) -> WebSocketStream<TcpStream> {
    welcome_with(listener, json!({})).await
}

async fn welcome_with(listener: &TcpListener, features: Value) -> WebSocketStream<TcpStream> {
    welcome_as(listener, features, None).await
}

async fn welcome_as(
    listener: &TcpListener,
    features: Value,
    version: Option<&str>,
) -> WebSocketStream<TcpStream> {
    welcomed(accept(listener).await, features, version).await
}

async fn welcomed<S: AsyncRead + AsyncWrite + Unpin>(
    mut socket: WebSocketStream<S>,
    features: Value,
    version: Option<&str>,
) -> WebSocketStream<S> {
    let hello = socket.next().await.unwrap().unwrap();
    assert!(hello.to_text().unwrap().contains("hello"));
    let info = json!({
        "type": "session",
        "message": {
            "type": "status",
            "payload": {
                "status": "server_info", "serverId": "srv_test", "features": features,
                "version": version,
            },
        },
    });
    let info = Message::text(info.to_string());
    socket.send(info).await.unwrap();
    socket
}

async fn end(client: &Client) -> String {
    let ended = client.until(|status| matches!(status.state, State::Disconnected { .. }));
    let ended = tokio::time::timeout(PATIENCE, ended).await.unwrap();
    ended.unwrap().last_error.unwrap()
}

#[tokio::test]
async fn nobody_listens() {
    // The system gives this port to nobody, so no other test can listen there meanwhile.
    let port = 1;
    let failure = client(port).connect().await.unwrap_err();
    assert!(failure.to_string().contains("refused"), "{failure}");
}

fn client_at(address: Address) -> Client {
    let introduction = Introduction::new(ClientId::new("test").unwrap(), WSClientType::Cli);
    let client = Client::start_with(Settings::new(address, introduction, || "q".into()));
    client.set_reconnects(false);
    client
}

#[tokio::test]
async fn a_socket_on_this_machine() {
    // The path of a socket has to be short.
    let path = std::env::temp_dir().join(format!("paseo-net-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let client = client_at(Address::at_socket(&path));
    let failure = client.connect().await.unwrap_err().to_string();
    let start = "Failed to connect to local daemon socket: ";
    assert!(failure.starts_with(start), "{failure}");

    let listener = UnixListener::bind(&path).unwrap();
    let client = client_at(Address::at_socket(&path));
    let daemon = async {
        let (stream, _) = listener.accept().await.unwrap();
        welcomed(accept_async(stream).await.unwrap(), json!({}), None).await
    };
    let (connected, _socket) = tokio::join!(client.connect(), daemon);
    connected.unwrap();
    std::fs::remove_file(&path).unwrap();
}

#[tokio::test]
async fn it_is_not_a_daemon() {
    let (listener, port) = listener().await;
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let answer = b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n";
        stream.write_all(answer).await.unwrap();
        // Keeps the connection, so that only the answer counts.
        tokio::time::sleep(PATIENCE).await;
    });
    let failure = client(port).connect().await.unwrap_err();
    assert_eq!(failure.to_string(), "Unexpected server response: 502");
}

#[tokio::test]
async fn the_daemon_says_goodbye() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, mut socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    let goodbye = CloseFrame {
        code: 1012.into(),
        reason: "Restarting".into(),
    };
    socket.close(Some(goodbye)).await.unwrap();
    while socket.next().await.is_some() {}
    drop(socket);
    assert_eq!(end(&client).await, "Restarting");
}

#[tokio::test]
async fn the_daemon_goes_without_a_word() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    drop(socket);
    assert_eq!(end(&client).await, "Transport closed (code 1006)");
}

#[tokio::test]
async fn it_connects_again_by_itself() {
    let (listener, port) = listener().await;
    let client = client(port);
    client.set_reconnects(true);
    let mut news = client.follow();
    let (connected, socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    drop(socket);
    let _socket = tokio::time::timeout(PATIENCE, welcome(&listener)).await;
    let mut states = vec![];
    while states
        .iter()
        .filter(|state| **state == State::Connected)
        .count()
        < 2
    {
        if let News::State(state) = news.recv().await.unwrap() {
            states.push(state);
        }
    }
    assert!(matches!(
        states[..],
        [
            State::Connecting { failures: 0 },
            State::Connected,
            State::Disconnected { .. },
            State::Connecting { failures: 1 },
            State::Connected
        ]
    ));
}

/// Nobody notices more of it than that the daemon is asked anew.
#[tokio::test]
async fn it_goes_another_way_once_that_one_is_open() {
    let at = |port: u16| {
        format!("ws://127.0.0.1:{port}/ws")
            .parse::<Address>()
            .unwrap()
    };
    let ((first, port), (second, other)) = (listener().await, listener().await);
    let client = client(port);
    let (connected, mut socket) = tokio::join!(client.connect(), welcome(&first));
    connected.unwrap();
    let mut news = client.follow();

    // Nobody listens there, so it stays where it is.
    let failure = client.move_to(at(1)).await.unwrap_err();
    assert!(failure.to_string().contains("refused"), "{failure}");
    assert_eq!(client.status().state, State::Connected);
    assert!(news.try_recv().is_err());

    let gone = async { while let Some(Ok(_)) = socket.next().await {} };
    let (moved, _open, ()) = tokio::join!(client.move_to(at(other)), welcome(&second), gone);
    moved.unwrap();
    let mut states = vec![];
    while states.last() != Some(&State::Connected) {
        if let Some(News::State(state)) = news.recv().await {
            states.push(state);
        }
    }
    let through = State::Connecting { failures: 0 };
    assert_eq!(states, [through, State::Connected]);
}

/// Also if the way before it was closed. The next loss is the new way's own.
#[tokio::test]
async fn it_goes_another_way_after_the_first_one_failed() {
    let (listener, port) = listener().await;
    let client = client(1);
    client.connect().await.unwrap_err();
    let address = format!("ws://127.0.0.1:{port}/ws").parse().unwrap();
    let (moved, open) = tokio::join!(client.move_to(address), welcome(&listener));
    moved.unwrap();
    let connected = client.until(|status| status.state == State::Connected);
    tokio::time::timeout(PATIENCE, connected).await.unwrap();
    assert_eq!(client.status().last_error, None);
    drop(open);
    end(&client).await;
}

#[tokio::test]
async fn a_daemon_that_restarts_can_have_a_new_version() {
    let (listener, port) = listener().await;
    let client = client(port);
    client.set_reconnects(true);
    let version = |client: &Client| client.status().server.and_then(|own| own.version.clone());
    let old = welcome_as(&listener, json!({}), Some("0.8.0"));
    let (connected, socket) = tokio::join!(client.connect(), old);
    connected.unwrap();
    assert_eq!(version(&client).as_deref(), Some("0.8.0"));

    drop(socket);
    let new = welcome_as(&listener, json!({}), Some("0.9.1"));
    let _socket = tokio::time::timeout(PATIENCE, new).await.unwrap();
    let back = client.until(|status| {
        let server = status.server.as_ref();
        server.is_some_and(|server| server.version.as_deref() == Some("0.9.1"))
    });
    tokio::time::timeout(PATIENCE, back).await.unwrap().unwrap();
}

#[tokio::test]
async fn the_daemon_hears_when_the_last_copy_is_gone() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, mut socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    let copy = client.clone();
    drop(client);
    assert_eq!(copy.status().state, State::Connected);
    drop(copy);
    hears(&mut socket, "client_heartbeat").await;
    let last = tokio::time::timeout(PATIENCE, socket.next()).await;
    let Some(Ok(Message::Close(Some(frame)))) = last.unwrap() else {
        panic!("no goodbye");
    };
    assert_eq!(frame.reason.as_str(), "Client closed");
    assert_eq!(u16::from(frame.code), 1000);
}

#[tokio::test]
async fn a_closed_client_answers_at_once() {
    let client = client(1);
    client.close();
    assert_eq!(client.connect().await, Err(Failure::Closed));
    let measured = client.measure(PATIENCE).await;
    assert_eq!(measured, Err(Failure::Closed));
}

/// The next message of this kind.
async fn hears(socket: &mut WebSocketStream<TcpStream>, kind: &str) -> Value {
    let heard = async {
        loop {
            let Message::Text(text) = socket.next().await.unwrap().unwrap() else {
                continue;
            };
            let mut said: Value = serde_json::from_str(&text).unwrap();
            if said["message"]["type"] == kind {
                return said["message"].take();
            }
        }
    };
    tokio::time::timeout(PATIENCE, heard).await.expect(kind)
}

async fn says(socket: &mut WebSocketStream<TcpStream>, kind: &str, payload: Value) {
    let message = json!({
        "type": "session", "message": { "type": kind, "payload": payload },
    });
    let message = Message::text(message.to_string());
    socket.send(message).await.unwrap();
}

/// Takes the client in again, and tells it what it asks about a creation.
async fn tells_of_creation(
    listener: &TcpListener,
    key: &Value,
    creation: Value,
) -> WebSocketStream<TcpStream> {
    let mut socket = welcome_with(listener, json!({ "creationLifecycle": true })).await;
    let asked = hears(&mut socket, "creation.subscribe.request").await;
    assert_eq!(asked["kind"], "agent");
    assert_eq!(&asked["idempotencyKey"], key);
    let payload = json!({
        "requestId": asked["requestId"], "subscriptionId": "s", "snapshot": creation, "error": null,
    });
    says(&mut socket, "creation.subscribe.response", payload).await;
    socket
}

fn creation(key: &Value, phase: &str, error: Option<&str>) -> Value {
    json!({
        "kind": "agent", "idempotencyKey": key, "revision": 1, "phase": phase,
        "workspaceId": null, "agentId": null, "error": error,
    })
}

fn new_agent() -> NewAgent {
    NewAgent {
        draft: "draft_1".into(),
        workspace: "w".into(),
        folder: "/tmp".into(),
        provider: "echo".into(),
        prompt: Draft {
            text: " Hello ".into(),
            ..Draft::default()
        },
        ..NewAgent::default()
    }
}

#[tokio::test]
async fn an_agent_is_asked_for_again_only_if_the_daemon_does_not_know_of_it() {
    let (listener, port) = listener().await;
    let client = client(port);
    client.set_reconnects(true);
    let features = json!({ "creationLifecycle": true });
    let (connected, mut socket) = tokio::join!(client.connect(), welcome_with(&listener, features));
    connected.unwrap();
    let daemon = async {
        const CREATE: &str = "agent.create.request";

        let mut first = hears(&mut socket, CREATE).await;
        drop(socket);
        let key = first["idempotencyKey"].clone();

        // It never arrived.
        let mut socket = tells_of_creation(&listener, &key, Value::Null).await;
        let mut second = hears(&mut socket, CREATE).await;
        first["requestId"].take();
        second["requestId"].take();
        assert_eq!(first, second);
        drop(socket);

        // This time it did, and the agent is on its way.
        let known = creation(&key, "accepted", None);
        let mut socket = tells_of_creation(&listener, &key, known).await;
        let mut failed = creation(&key, "failed", Some("No such model"));
        failed["subscriptionId"] = json!("s");
        failed["revision"] = json!(2);
        says(&mut socket, "agent.create.update", failed).await;
        while let Some(Ok(message)) = socket.next().await {
            assert!(!message.to_string().contains(CREATE), "it asked again");
        }
    };
    let start = async {
        let started = client.start_agent(new_agent()).await;
        client.close();
        started
    };
    let both = async { tokio::join!(start, daemon) };
    let (started, ()) = tokio::time::timeout(PATIENCE, both).await.unwrap();
    let Err(Failure::Refused { error, .. }) = started else {
        panic!("{started:?}");
    };
    assert_eq!(error, "No such model");
}

fn made(folder: &str) -> Value {
    json!({
        "id": "w", "projectId": "p", "projectDisplayName": "One", "projectRootPath": "/repos/one",
        "workspaceDirectory": folder, "projectKind": "git", "workspaceKind": "worktree",
        "name": "two", "status": "done", "activityAt": null,
    })
}

fn new_workspace() -> NewWorkspace {
    let source = json!({ "kind": "directory", "path": "/tmp", "projectId": "p" });
    NewWorkspace {
        draft: "draft_1".into(),
        source: serde_json::from_value(source).unwrap(),
        agent: Some(new_agent()),
        about: String::new(),
    }
}

#[tokio::test]
async fn a_workspace_shows_before_its_agent_is_there() {
    let (listener, port) = listener().await;
    let client = client(port);
    let features = json!({ "creationLifecycle": true });
    let (connected, mut socket) = tokio::join!(client.connect(), welcome_with(&listener, features));
    connected.unwrap();
    let (tell, told) = tokio::sync::oneshot::channel();
    let daemon = async {
        let asked = hears(&mut socket, "workspace.create.request").await;
        assert_eq!(asked["agent"]["initialPrompt"], "Hello");
        assert_eq!(asked["firstAgentContext"]["prompt"], "Hello");
        let mut other = creation(&json!("other"), "workspace_ready", None);
        other["kind"] = json!("workspace");
        other["workspace"] = made("/other");
        let mut own = other.clone();
        own["idempotencyKey"] = asked["idempotencyKey"].clone();
        own["workspace"] = made("/tmp");
        says(&mut socket, "workspace.create.update", other).await;
        says(&mut socket, "workspace.create.update", own).await;
        assert_eq!(told.await.unwrap(), "/tmp");
        let failed = json!({
            "requestId": asked["requestId"], "workspace": made("/tmp"), "setupTerminalId": null,
            "error": "No such model",
        });
        says(&mut socket, "workspace.create.response", failed).await;
    };
    let ready = |workspace: &CreationSnapshotWorkspace| {
        tell.send(workspace.workspace_directory.clone().unwrap())
            .unwrap();
    };
    let both = async { tokio::join!(client.create_workspace(new_workspace(), ready), daemon) };
    let (failed, ()) = tokio::time::timeout(PATIENCE, both).await.unwrap();
    assert!(
        matches!(&failed, Err(Failure::Refused { error, .. }) if error == "No such model"),
        "{failed:?}"
    );
}

#[tokio::test]
async fn an_older_daemon_makes_the_workspace_and_then_its_agent() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, mut socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    let daemon = async {
        let asked = hears(&mut socket, "workspace.create.request").await;
        assert_eq!(asked["agent"], Value::Null);
        assert_eq!(asked["idempotencyKey"], Value::Null);
        let answer = json!({
            "requestId": asked["requestId"], "workspace": made("/trees/two"),
            "setupTerminalId": null, "error": null,
        });
        says(&mut socket, "workspace.create.response", answer).await;
        let asked = hears(&mut socket, "create_agent_request").await;
        assert_eq!(asked["workspaceId"], "w");
        assert_eq!(asked["config"]["cwd"], "/trees/two");
        let refused = json!({
            "status": "agent_create_failed", "requestId": asked["requestId"], "error": "No",
        });
        says(&mut socket, "status", refused).await;
    };
    let mut early = None;
    let ready = |workspace: &CreationSnapshotWorkspace| early = Some(workspace.id.clone());
    let both = async { tokio::join!(client.create_workspace(new_workspace(), ready), daemon) };
    let (refused, ()) = tokio::time::timeout(PATIENCE, both).await.unwrap();
    assert!(
        matches!(&refused, Err(Failure::Refused { error, .. }) if error == "No"),
        "{refused:?}"
    );
    assert_eq!(early.as_deref(), Some("w"));
}

#[tokio::test]
async fn an_older_daemon_is_not_asked_for_an_agent_twice() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, mut socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    let daemon = async {
        let asked = hears(&mut socket, "create_agent_request").await;
        assert_eq!(asked["idempotencyKey"], Value::Null);
        assert_eq!(asked["initialPrompt"], "Hello");
        let refused = json!({
            "status": "agent_create_failed", "requestId": asked["requestId"], "error": "No",
        });
        says(&mut socket, "status", refused).await;
        hears(&mut socket, "create_agent_request").await;
        drop(socket);
    };
    let start = async {
        let refused = client.start_agent(new_agent()).await;
        (refused, client.start_agent(new_agent()).await)
    };
    let both = async { tokio::join!(start, daemon) };
    let ((refused, lost), ()) = tokio::time::timeout(PATIENCE, both).await.unwrap();
    assert!(
        matches!(&refused, Err(Failure::Refused { error, .. }) if error == "No"),
        "{refused:?}"
    );
    assert!(
        matches!(lost, Err(Failure::Lost { sent: true, .. })),
        "{lost:?}"
    );
}

fn subagent(id: &str, status: &str) -> Value {
    json!({
        "id": id, "parentAgentId": "agent", "provider": "echo", "title": null,
        "description": id, "status": status, "createdAt": "2026-01-01T00:00:00.000Z",
        "updatedAt": "2026-01-01T00:00:00.000Z", "toolCallId": null,
    })
}

/// Waits until these are in the list of the agent.
async fn lists(subagents: &mut FollowedSubagents, wanted: &[&str]) {
    let listed = |subagents: &FollowedSubagents| {
        let shown = subagents.shown();
        let ids = shown
            .started_by("agent", None)
            .map(|own| own.said.id.clone());
        ids.collect::<Vec<_>>() == wanted
    };
    let wait = async {
        while !listed(subagents) {
            subagents.changed().await.unwrap();
        }
    };
    let waited = tokio::time::timeout(PATIENCE, wait).await;
    waited.unwrap_or_else(|_| panic!("{wanted:?} never came"));
}

/// Agrees to tell of changes, and answers what there is.
async fn tells_of_subagents(socket: &mut WebSocketStream<TcpStream>, all: Value) {
    let asked = hears(socket, "session.events.set_subscription.request").await;
    assert_eq!(asked["events"], json!(["agent.provider_subagents.update"]));
    let agreed = json!({ "requestId": asked["requestId"], "subscriptionId": "s" });
    says(socket, "session.events.set_subscription.response", agreed).await;
    let asked = hears(socket, "agent.provider_subagents.list.request").await;
    assert_eq!(asked["parentAgentId"], "agent");
    let list = json!({
        "requestId": asked["requestId"], "parentAgentId": "agent", "subagents": all, "error": null,
    });
    says(socket, "agent.provider_subagents.list.response", list).await;
}

#[tokio::test]
async fn subagents_of_a_provider_are_followed_and_archived() {
    let (listener, port) = listener().await;
    let client = client(port);
    client.set_reconnects(true);
    // This waits for the connection.
    client.follow_subagents("agent");
    let mut subagents = client.subagents();
    let features = json!({
        "providerSubagents": true, "providerSubagentNesting": true,
        "providerSubagentArchive": true,
    });
    let welcomed = welcome_with(&listener, features.clone());
    let (connected, mut socket) = tokio::join!(client.connect(), welcomed);
    connected.unwrap();
    let both = json!([subagent("a", "running"), subagent("b", "completed")]);
    tells_of_subagents(&mut socket, both).await;
    lists(&mut subagents, &["a", "b"]).await;

    const UPDATE: &str = "agent.provider_subagents.update";
    let news = |id: &str, status: &str| json!({ "subscriptionId": "s", "kind": "upsert", "subagent": subagent(id, status) });
    says(&mut socket, UPDATE, news("a", "completed")).await;
    says(&mut socket, UPDATE, news("c", "completed")).await;
    lists(&mut subagents, &["a", "b", "c"]).await;

    let ids = vec!["a".into(), "b".into()];
    let archived = client.archive_subagents("agent", ids, None);
    let answer = async {
        let asked = hears(&mut socket, "agent.provider_subagents.archive.request").await;
        assert_eq!(asked["subagentIds"], json!(["a", "b"]));
        assert!(asked.get("parentSubagentId").is_none());
        // They are gone before the daemon answers.
        lists(&mut subagents, &["c"]).await;
        let one = json!({ "subagentId": "a", "archivedAt": "2026-01-02T00:00:00.000Z" });
        let answer = json!({
            "requestId": asked["requestId"], "parentAgentId": "agent", "archived": [one],
            "skippedIds": ["b"], "error": null,
        });
        says(
            &mut socket,
            "agent.provider_subagents.archive.response",
            answer,
        )
        .await;
    };
    let (archived, ()) = tokio::join!(archived, answer);
    archived.unwrap();
    lists(&mut subagents, &["b", "c"]).await;

    // What is new meanwhile is asked for.
    drop(socket);
    let mut socket = welcome_with(&listener, features).await;
    tells_of_subagents(&mut socket, json!([subagent("d", "running")])).await;
    lists(&mut subagents, &["d"]).await;
}

#[tokio::test]
async fn an_older_daemon_only_hides_subagents() {
    let (listener, port) = listener().await;
    let client = client(port);
    let features = json!({ "providerSubagents": true });
    let welcomed = welcome_with(&listener, features);
    let (connected, mut socket) = tokio::join!(client.connect(), welcomed);
    connected.unwrap();
    let mut subagents = client.subagents();
    client.follow_subagents("agent");
    let both = json!([subagent("a", "completed"), subagent("b", "completed")]);
    tells_of_subagents(&mut socket, both).await;
    lists(&mut subagents, &["a", "b"]).await;
    let hidden = client.archive_subagents("agent", vec!["a".into()], None);
    hidden.await.unwrap();
    lists(&mut subagents, &["b"]).await;
}

#[tokio::test]
async fn an_agent_is_loaded_again_and_then_its_chat() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, mut socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    for (has_diverged, chat_comes) in [(false, true), (true, true), (false, false)] {
        let daemon = async {
            let asked = hears(&mut socket, "refresh_agent_request").await;
            assert_eq!(asked["agentId"], "a");
            let mut answer = json!({
                "requestId": asked["requestId"], "agentId": "a", "status": "agent_refreshed",
            });
            if has_diverged {
                answer["historyDiverged"] = true.into();
            }
            says(&mut socket, "status", answer).await;
            let asked = hears(&mut socket, "fetch_agent_timeline_request").await;
            assert_eq!(asked["direction"], "tail");
            let answer = json!({
                "requestId": asked["requestId"], "agentId": "a", "agent": null, "direction": "tail",
                "projection": "projected", "epoch": "e", "reset": false, "staleCursor": false,
                "gap": false, "window": { "minSeq": 0, "maxSeq": 0, "nextSeq": 1 },
                "startCursor": null, "endCursor": null, "hasOlder": false, "hasNewer": false,
                "entries": [], "error": if chat_comes { Value::Null } else { json!("No such agent") },
            });
            says(&mut socket, "fetch_agent_timeline_response", answer).await;
        };
        let (reloaded, ()) = tokio::join!(client.reload_agent("a"), daemon);
        assert_eq!(reloaded.ok(), chat_comes.then_some(has_diverged));
    }
}

#[tokio::test]
async fn the_daemon_can_refuse_to_detach_an_agent() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, mut socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    for (accepted, error) in [(true, Value::Null), (false, json!("No such agent"))] {
        let answer = async {
            let asked = hears(&mut socket, "agent.detach.request").await;
            assert_eq!(asked["agentId"], "child");
            let answer = json!({
                "requestId": asked["requestId"], "agentId": "child", "accepted": accepted,
                "error": error,
            });
            says(&mut socket, "agent.detach.response", answer).await;
        };
        let (detached, ()) = tokio::join!(client.detach_agent("child"), answer);
        assert_eq!(detached.is_ok(), accepted, "{detached:?}");
    }
}

/// Says that a file is there, and hands it out as `answer` says.
async fn hands_out(answer: &'static [u8]) -> Result<Vec<u8>, String> {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, mut socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    let daemon = tokio::spawn(async move {
        let question = hears(&mut socket, "file_download_token_request").await;
        let granted = json!({
            "type": "session",
            "message": {
                "type": "file_download_token_response",
                "payload": {
                    "cwd": "/repo", "path": "a", "token": "t&1", "fileName": "a", "mimeType": null,
                    "size": 5, "error": null, "requestId": question["requestId"],
                },
            },
        });
        socket
            .send(Message::text(granted.to_string()))
            .await
            .unwrap();
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut asked = vec![0; 1000];
        let length = stream.read(&mut asked).await.unwrap();
        let asked = String::from_utf8_lossy(&asked[..length]).into_owned();
        stream.write_all(answer).await.unwrap();
        asked
    });
    let file = ReadFile::new("/repo", "a");
    let announced = client.announce(&file).await.unwrap();
    let got = async {
        let mut download = announced.fetch().await?;
        let mut all = vec![];
        while let Some(piece) = download.next().await? {
            all.extend(piece);
        }
        Ok::<_, NotDownloaded>(all)
    };
    let got = tokio::time::timeout(PATIENCE, got).await.unwrap();
    let asked = daemon.await.unwrap();
    assert!(
        asked.starts_with("GET /api/files/download?token=t%261 HTTP/1.1\r\n"),
        "{asked}"
    );
    got.map_err(|why| why.to_string())
}

#[tokio::test]
async fn only_the_file_itself_is_downloaded() {
    let whole = hands_out(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhello").await;
    assert_eq!(whole.as_deref(), Ok(&b"hello"[..]));
    let part = hands_out(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhel").await;
    assert_eq!(part.unwrap_err(), "Failed to download file.");
    let page = b"HTTP/1.1 302 Found\r\nlocation: /login\r\ncontent-length: 0\r\n\r\n";
    let elsewhere = hands_out(page).await;
    assert_eq!(
        elsewhere.unwrap_err(),
        "Failed to download file (HTTP 302)."
    );
}

/// Hands a file out over a local socket, where there is no HTTP.
async fn hands_over(size: u64, content: Option<&str>) -> Result<Vec<u8>, String> {
    let id = NEXT_SOCKET.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("paseo-file-{}-{id}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).unwrap();
    let client = client_at(Address::at_socket(&path));
    let daemon = async {
        let (stream, _) = listener.accept().await.unwrap();
        welcomed(accept_async(stream).await.unwrap(), json!({}), None).await
    };
    let (connected, mut socket) = tokio::join!(client.connect(), daemon);
    connected.unwrap();
    std::fs::remove_file(&path).unwrap();
    let encoding = content.map_or("none", |_| "utf-8");
    let content = content.map(String::from);
    let daemon = tokio::spawn(async move {
        while let Some(Ok(question)) = socket.next().await {
            let Message::Text(question) = question else {
                continue;
            };
            let question: Value = serde_json::from_str(&question).unwrap();
            let question = &question["message"];
            let id = &question["requestId"];
            let (kind, payload) = match question["type"].as_str() {
                Some("file_download_token_request") => (
                    "file_download_token_response",
                    json!({
                        "cwd": "/repo", "path": "a", "token": "t", "fileName": "a b",
                        "mimeType": null, "size": size, "error": null, "requestId": id,
                    }),
                ),
                Some("file_explorer_request") => {
                    let mut file = json!({
                        "path": "a", "kind": "text", "encoding": encoding,
                        "mimeType": "text/plain", "size": size,
                        "modifiedAt": "2026-01-01T00:00:00.000Z",
                    });
                    if let Some(content) = &content {
                        file["content"] = json!(content);
                    }
                    let payload = json!({
                        "cwd": "/repo", "path": "a", "mode": "file", "directory": null,
                        "file": file, "error": null, "requestId": id,
                    });
                    ("file_explorer_response", payload)
                }
                _ => continue,
            };
            let answer = json!({
                "type": "session", "message": { "type": kind, "payload": payload },
            });
            let answer = Message::text(answer.to_string());
            socket.send(answer).await.unwrap();
        }
    });
    let got = async {
        let announced = client.announce(&ReadFile::new("/repo", "a")).await?;
        let mut download = announced.fetch().await?;
        assert_eq!(download.size(), None);
        let all = download.next().await?.unwrap();
        assert_eq!(download.next().await?, None);
        Ok::<_, NotDownloaded>(all)
    };
    let got = tokio::time::timeout(PATIENCE, got).await.unwrap();
    daemon.abort();
    got.map_err(|why| why.to_string())
}

#[tokio::test]
async fn without_http_the_connection_brings_the_file() {
    let whole = hands_over(5, Some("hello")).await;
    assert_eq!(whole.as_deref(), Ok(&b"hello"[..]));
    // Older daemons can't send a file that is no text.
    let nothing = hands_over(5, None).await.unwrap_err();
    let incomplete = "File transfer incomplete: expected 5 bytes, received 0.";
    assert_eq!(nothing, incomplete);
    let large = hands_over(64 * 1024 * 1024 + 1, None).await.unwrap_err();
    assert_eq!(large, "a b is too large (max 64 MB)");
}

#[tokio::test]
async fn the_daemon_hears_where_the_user_is_with_each_connection() {
    let (listener, port) = listener().await;
    let client = client(port);
    client.set_reconnects(true);
    client.set_focus(Focus {
        agent: None,
        terminal: Some("t".into()),
    });
    client.set_visible(false);
    client.came_to_front();
    for _ in 0..2 {
        let mut socket = welcome(&listener).await;
        let told = hears(&mut socket, "client_heartbeat").await;
        assert_eq!(told["focusedTerminalId"], "t");
        assert_eq!(told["appVisible"], false);
        socket.close(None).await.unwrap();
    }
}

fn usage_report(id: &str) -> Value {
    let report = json!({ "status": "available", "windows": [] });
    json!({
        "id": id, "sourceId": id, "sourceLabel": id, "account": {},
        "fetchedAt": "2026-01-01T00:00:00.000Z", "report": report,
    })
}

#[tokio::test]
async fn usage_is_told_one_by_one_and_by_itself() {
    let (listener, port) = listener().await;
    let client = client(port);
    let features = json!({ "usageSources": true, "usageReportUpdates": true });
    let (connected, mut socket) = tokio::join!(client.connect(), welcome_with(&listener, features));
    connected.unwrap();
    let (told, mut heard) = tokio::sync::mpsc::unbounded_channel();
    let wanted = Wanted {
        only: None,
        is_forced: true,
    };
    let listed = client.list_usage(wanted, move |report| told.send(report.id.0).unwrap());
    let answers = async {
        const UPDATE: &str = "usage.list_reports.update";
        let asked = hears(&mut socket, "usage.list_reports.request").await;
        assert_eq!(asked["forceRefresh"], true);
        assert!(asked.get("reportIds").is_none());
        let update =
            |request: &Value, id| json!({ "requestId": request, "report": usage_report(id) });
        says(&mut socket, UPDATE, update(&asked["requestId"], "one")).await;
        assert_eq!(heard.recv().await.unwrap(), "one");
        says(&mut socket, UPDATE, update(&json!("another"), "stranger")).await;
        says(&mut socket, UPDATE, update(&asked["requestId"], "two")).await;
        let end = json!({ "requestId": asked["requestId"], "error": null });
        says(&mut socket, "usage.list_reports.response", end).await;
    };
    let (listed, ()) = tokio::join!(listed, answers);
    let ids: Vec<_> = listed.unwrap().into_iter().map(|own| own.id.0).collect();
    assert_eq!(ids, ["one", "two"]);

    let mut news = client.usage_news();
    let asked = hears(&mut socket, "session.events.set_subscription.request").await;
    assert_eq!(asked["events"], json!(["status.usage_report_changed"]));
    let agreed = json!({ "requestId": asked["requestId"], "subscriptionId": "s" });
    says(
        &mut socket,
        "session.events.set_subscription.response",
        agreed,
    )
    .await;
    let changed = json!({ "status": "usage_report_changed", "report": usage_report("three"), "subscriptionId": "s" });
    says(&mut socket, "status", changed).await;
    let report = tokio::time::timeout(PATIENCE, news.next()).await.unwrap();
    assert_eq!(report.unwrap().id.0, "three");
}

#[tokio::test]
async fn an_older_daemon_tells_the_usage_of_its_providers() {
    let (listener, port) = listener().await;
    let client = client(port);
    let features = json!({ "providerUsageList": true });
    let (connected, mut socket) = tokio::join!(client.connect(), welcome_with(&listener, features));
    connected.unwrap();
    let wanted = Wanted {
        only: Some("codex".into()),
        is_forced: false,
    };
    let listed = client.list_usage(wanted, |_| {});
    let answer = async {
        let asked = hears(&mut socket, "provider.usage.list.request").await;
        let provider = |id: &str| json!({ "providerId": id, "displayName": id, "status": "available", "planLabel": null, "windows": [] });
        let all = json!({
            "requestId": asked["requestId"], "fetchedAt": "2026-01-01T00:00:00.000Z",
            "providers": [provider("claude"), provider("codex")],
        });
        says(&mut socket, "provider.usage.list.response", all).await;
    };
    let (listed, ()) = tokio::join!(listed, answer);
    let listed = listed.unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].id.0 == "codex" && listed[0].icon.is_some());
}

#[tokio::test]
async fn a_daemon_without_usage_is_not_asked() {
    let (listener, port) = listener().await;
    let client = client(port);
    let (connected, _socket) = tokio::join!(client.connect(), welcome(&listener));
    connected.unwrap();
    let listed = client.list_usage(Wanted::default(), |_| {}).await;
    assert_eq!(
        listed.unwrap_err().to_string(),
        "Update the host to see usage."
    );
}
