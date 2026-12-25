//! The client together with the original Paseo daemon.
//!
//! They need Node and `parity/node_modules`, so `node scripts/check.mjs --only client-original`
//! runs them.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use paseo_client::Failure;
use paseo_client::connection::State;
use paseo_client::directory::{self, Intent, Placement, Progress};
use paseo_client::hello::{ClientId, Introduction, Password};
use paseo_client::synced::{Shown, Status, WorkspaceArchive};
use paseo_network::{Client, Event, Followed, Subscription, Synced};
use paseo_protocol::{
    ArchiveWorkspaceRequest, FetchWorkspacesRequestMessage, OpenProjectRequest,
    SessionOutboundMessage, WSClientType, WorkspaceUpdateMessagePayload,
};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

const PATIENCE: Duration = Duration::from_secs(40);

/// It stops when this is dropped, because nobody writes to it any more.
struct Daemon {
    child: Child,
    orders: Option<ChildStdin>,
    lines: Lines<BufReader<ChildStdout>>,
    address: String,
}

impl Daemon {
    async fn start(password: Option<&str>) -> Self {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../compare/daemon.ts");
        let mut child = Command::new("node")
            .arg(script)
            .args(password)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let address = lines.next_line().await.unwrap().expect("a daemon");
        Self {
            orders: child.stdin.take(),
            child,
            lines,
            address,
        }
    }

    async fn order(&mut self, order: &str) {
        let orders = self.orders.as_mut().unwrap();
        orders.write_all(order.as_bytes()).await.unwrap();
        orders.write_all(b"\n").await.unwrap();
        self.lines.next_line().await.unwrap().expect("a daemon");
    }

    async fn end(mut self) {
        self.orders = None;
        let ended = tokio::time::timeout(PATIENCE, self.child.wait()).await;
        assert!(ended.unwrap().unwrap().success());
    }

    fn client(&self, name: &str, password: Option<&str>) -> Client {
        let client = ClientId::new(name).unwrap();
        let mut introduction = Introduction::new(client, WSClientType::Cli);
        introduction.password = password.and_then(|password| Password::new(password.into()));
        Client::start(self.address.parse().unwrap(), introduction)
    }
}

async fn open_project(client: &Client, folder: &Path) -> String {
    let open = OpenProjectRequest {
        r#type: Default::default(),
        cwd: folder.to_str().unwrap().into(),
        request_id: String::new(),
    };
    let opened = client.ask(open).await.unwrap();
    opened.payload.workspace.as_ref().unwrap().id.clone()
}

async fn archive(client: &Client, workspace: &str) {
    let archive = ArchiveWorkspaceRequest {
        r#type: Default::default(),
        workspace_id: workspace.into(),
        force: None,
        request_id: String::new(),
    };
    let archived = client.ask(archive).await.unwrap();
    assert_eq!(archived.payload.error, None);
}

/// Waits until the list is up to date and has these, newest first.
async fn shows(archive: &mut Synced<WorkspaceArchive>, workspaces: &[&str]) {
    let shows = |shown: Shown<WorkspaceArchive>| {
        let Some(list) = shown.list.filter(|_| shown.status == Status::Ready) else {
            return false;
        };
        let ids = list.items().iter().map(|one| one.workspace_id.as_str());
        ids.eq(workspaces.iter().copied())
    };
    let shown = async {
        while !shows(archive.shown()) {
            archive.changed().await.expect("an open client");
        }
    };
    let shown = tokio::time::timeout(PATIENCE, shown).await;
    shown.unwrap_or_else(|_| panic!("{:?}", archive.shown()));
}

async fn next<A: paseo_client::Ask>(subscription: &mut Subscription<A>) -> Event<A> {
    let next = tokio::time::timeout(PATIENCE, subscription.next()).await;
    next.expect("something new")
        .expect("an open client")
        .unwrap()
}

fn workspaces() -> FetchWorkspacesRequestMessage {
    let request = json!({ "type": "fetch_workspaces_request", "requestId": "", "subscribe": {} });
    serde_json::from_value(request).unwrap()
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_state_and_its_updates_live_through_a_restart() {
    let mut daemon = Daemon::start(None).await;
    let client = daemon.client("reader", None);
    // Before it connects, as an app does.
    let mut seen = client.subscribe(workspaces());
    client.connect().await.unwrap();
    let server = client.status().server.unwrap();
    assert_eq!(server.server_id, "srv_parity");
    assert_eq!(server.version.as_deref(), Some("0.22.4"));
    let Event::Snapshot(first) = next(&mut seen).await else {
        panic!("an update before the state");
    };
    assert!(first.payload.entries.is_empty());
    assert!(client.measure(PATIENCE).await.unwrap() < PATIENCE);

    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-project-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let writer = daemon.client("writer", None);
    writer.connect().await.unwrap();
    let workspace = open_project(&writer, &folder).await;
    loop {
        if let Event::Update(message) = next(&mut seen).await
            && let SessionOutboundMessage::WorkspaceUpdate(update) = &*message
            && let WorkspaceUpdateMessagePayload::Upsert(changed) = &update.payload
            && changed.workspace.id == workspace
        {
            break;
        }
    }

    let lost = client.until(|status| status.state != State::Connected);
    tokio::join!(daemon.order("restart"), lost);
    let again = loop {
        if let Event::Snapshot(again) = next(&mut seen).await {
            break again;
        }
    };
    let ids: Vec<_> = again.payload.entries.iter().map(|one| &one.id).collect();
    assert_eq!(ids, [&workspace]);

    drop((client, writer));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_list_stays_the_same_as_the_daemons() {
    let mut daemon = Daemon::start(None).await;
    let client = daemon.client("reader", None);
    let mut archived = client.sync(WorkspaceArchive);
    assert_eq!(archived.shown().status, Status::Loading);
    client.connect().await.unwrap();
    shows(&mut archived, &[]).await;

    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-archive-{}", std::process::id()));
    let mut workspaces = vec![];
    let writer = daemon.client("writer", None);
    writer.connect().await.unwrap();
    for name in ["first", "second"] {
        let folder = folder.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        workspaces.push(open_project(&writer, &folder).await);
    }
    let [first, second] = [&*workspaces[0], &*workspaces[1]];
    archive(&writer, first).await;
    shows(&mut archived, &[first]).await;

    // What happens while nobody listens comes with the next connection.
    let lost = client.until(|status| status.state != State::Connected);
    tokio::join!(daemon.order("restart"), lost);
    writer.connect().await.unwrap();
    archive(&writer, second).await;
    shows(&mut archived, &[second, first]).await;

    let read = client.read(WorkspaceArchive).await.unwrap();
    assert_eq!(read.items().len(), 2);
    drop((client, writer));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

/// Waits until the directory is up to date and looks like this.
async fn looks(directory: &mut Followed, looks: impl Fn(&directory::Shown) -> bool) {
    let is_ready = |shown: &directory::Shown| {
        let both = [&shown.agents_progress, &shown.workspaces_progress];
        both == [&Progress::Ready; 2] && looks(shown)
    };
    let done = async {
        while !is_ready(&directory.shown()) {
            directory.changed().await.expect("an open client");
        }
    };
    let done = tokio::time::timeout(PATIENCE, done).await;
    done.unwrap_or_else(|_| panic!("{:?}", directory.shown()));
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn the_directory_follows_the_daemon() {
    let mut daemon = Daemon::start(None).await;
    let client = daemon.client("reader", None);
    let mut directory = client.directory();
    client.connect().await.unwrap();
    looks(&mut directory, |shown| shown.workspaces.iter().count() == 0).await;

    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-directory-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let writer = daemon.client("writer", None);
    writer.connect().await.unwrap();
    let workspace = open_project(&writer, &folder).await;
    looks(&mut directory, |shown| {
        let project = |id| shown.workspaces.project(id).is_some();
        let own = shown.workspaces.get(&workspace);
        own.is_some_and(|own| own.project_id.as_deref().is_some_and(project))
    })
    .await;

    let create = json!({
        "type": "create_agent_request", "requestId": "create", "workspaceId": workspace,
        "config": { "provider": "echo", "cwd": folder },
    });
    writer
        .tell(serde_json::from_value(create).unwrap())
        .await
        .unwrap();
    let is_placed = |shown: &directory::Shown| {
        let mut agents = shown.agents.iter();
        let agent = agents.next().filter(|_| agents.next().is_none());
        agent.is_some_and(|agent| {
            agent.said.workspace_id.as_ref() == Some(&workspace)
                && matches!(agent.placement, Placement::Project(_))
        })
    };
    looks(&mut directory, is_placed).await;

    // What happens while nobody listens comes with the next connection.
    let lost = client.until(|status| status.state != State::Connected);
    tokio::join!(daemon.order("restart"), lost);
    looks(&mut directory, is_placed).await;

    // It is gone at once, and stays so when the daemon followed.
    let hidden = client.intend(&workspace, Intent::Archive);
    looks(&mut directory, |shown| shown.workspaces.iter().count() == 0).await;
    writer.connect().await.unwrap();
    archive(&writer, &workspace).await;
    looks(&mut directory, |shown| {
        shown.workspaces.iter().count() == 0 && shown.agents.iter().count() == 0
    })
    .await;
    hidden.agreed();

    drop((client, writer));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn the_password_has_to_be_right() {
    for password in ["plain-password", "with a space"] {
        let daemon = Daemon::start(Some(password)).await;
        for (given, reason) in [
            (None, "Password required"),
            (Some("wrong"), "Incorrect password"),
            (Some("wrong too"), "Incorrect password"),
        ] {
            let client = daemon.client("guest", given);
            let failure = client.connect().await.unwrap_err();
            assert_eq!(failure.to_string(), reason);
            assert!(matches!(failure, Failure::Rejected(_)));
        }
        let client = daemon.client("owner", Some(password));
        client.connect().await.unwrap();
        daemon.end().await;
    }
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn large_messages_arrive_in_parts() {
    let daemon = Daemon::start(None).await;
    let client = daemon.client("large", None);
    client.connect().await.unwrap();
    // A folder that cannot exist: the daemon has to read it all to say so.
    let open = OpenProjectRequest {
        r#type: Default::default(),
        cwd: format!("/{}", "x".repeat(40 * 1024 * 1024)),
        request_id: String::new(),
    };
    let answer = client.ask(open).await;
    assert!(
        matches!(&answer, Ok(answer) if answer.payload.workspace.is_none())
            || matches!(answer, Err(Failure::Refused { .. })),
    );
    assert_eq!(client.status().state, State::Connected);
    daemon.end().await;
}
