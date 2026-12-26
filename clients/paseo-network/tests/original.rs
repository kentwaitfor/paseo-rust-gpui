//! The client together with the original Paseo daemon.
//!
//! They need Node and `parity/node_modules`, so `node scripts/check.mjs --only client-original`
//! runs them.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use paseo_changes::{Body, Comparison, Diff, Wish};
use paseo_client::chat::{Content, Picture};
use paseo_client::chats::{self, Activity, OpenChat};
use paseo_client::checkouts::branches::NotSwitched;
use paseo_client::checkouts::{Action, ActionKind, CheckoutStatus, Fetched, Progress as Done};
use paseo_client::connection::State;
use paseo_client::creation::{Boundary, MadeWorkspace, NewAgent, NewWorkspace, made_at_once};
use paseo_client::daemon_config::Shown as DaemonSettings;
use paseo_client::directory::{
    self, ArchiveWish, Choice, Intent, Placement, Progress, Wanted, WishNews,
};
use paseo_client::files::folders::{Change, EntryKind, Listed, NotChanged};
use paseo_client::files::open::{News as FileEvent, Shown as ShownFile, Trouble};
use paseo_client::files::{FileKind, Read, ReadFile};
use paseo_client::hello::{ClientId, Introduction, Password};
use paseo_client::prompts::Draft;
use paseo_client::sessions::{Home, Import, Wanted as WantedSessions};
use paseo_client::synced::{Shown, Status, WorkspaceArchive};
use paseo_client::terminals::{List, Place};
use paseo_client::upload::File;
use paseo_client::{Failure, Settings};
use paseo_network::{
    Changes, Client, Event, FileNews, Followed, FollowedChats, FollowedConfig, NewTerminal,
    Providers, Queue, Shelf, Shows, Subscription, Synced, Watched, WorkspaceLabels,
    WorkspaceTerminals,
};
use paseo_protocol::{
    ActiveTurnBehavior, AgentSnapshotPayload, AgentStatus, ArchiveWorkspaceRequest,
    CreateAgentRequestMessage, CreationSnapshotWorkspace, FetchWorkspacesRequestMessage,
    OpenProjectRequest, ProviderSnapshotEntry, ProviderSnapshotEntryStatus,
    SendAgentMessageRequest, SessionOutboundMessage, SetDaemonConfigRequestMessage,
    SubscribeTerminalRequest, WSClientType, WorkspaceCreateRequestSource, WorkspaceLabelColor,
    WorkspaceLabelDefinition, WorkspaceScriptLifecycle, WorkspaceScriptPayload,
    WorkspaceUpdateMessagePayload,
};
use paseo_terminal::attachment::{self, TerminalId};
use paseo_terminal::claims::Intent as SizeIntent;
use paseo_terminal::keyboard::{Held, Key, Modifiers, Press, Reaction, Situation, System, react};
use paseo_terminal::modes::ModeTracker;
use paseo_terminal::session::{self, Abilities, Order, Session};
use paseo_terminal::size::Size;
use paseo_terminal::stream::Event as Screen;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::watch;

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
        Client::start_with(self.settings(name, password))
    }

    fn settings(&self, name: &str, password: Option<&str>) -> Settings {
        let client = ClientId::new(name).unwrap();
        let mut introduction = Introduction::new(client, WSClientType::Cli);
        introduction.password = password.and_then(|password| Password::new(password.into()));
        let mut ids = 0;
        let new_id = move || {
            ids += 1;
            format!("{ids}")
        };
        Settings::new(self.address.parse().unwrap(), introduction, new_id)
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

/// Waits until this is known and looks like this.
async fn knows<T: Clone + PartialEq + std::fmt::Debug>(
    watched: &mut Watched<T>,
    looks: impl Fn(&T) -> bool,
) {
    let done = async {
        let knows = |shown: Fetched<T>| shown.value.is_some_and(|value| looks(&value));
        while !knows(watched.shown()) {
            watched.changed().await.expect("an open client");
        }
    };
    let done = tokio::time::timeout(PATIENCE, done).await;
    done.unwrap_or_else(|_| panic!("{:?}", watched.shown()));
}

fn git(folder: &Path, arguments: &[&str]) {
    let own = ["-c", "user.name=Test", "-c", "user.email=test@example.com"];
    let mut git = std::process::Command::new("git");
    git.current_dir(folder).args(own).args(arguments);
    git.env("GIT_CONFIG_GLOBAL", "/dev/null");
    let output = git.output().unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_checkout_follows_the_daemon() {
    let mut daemon = Daemon::start(None).await;
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-checkout-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "-q", "-b", "main"]);
    std::fs::write(folder.join("a.txt"), "one\n").unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "-q", "-m", "first"]);

    let client = daemon.client("reader", None);
    client.connect().await.unwrap();
    open_project(&client, &folder).await;
    let checkout = client.checkout(folder.to_str().unwrap());
    let mut status = checkout.status();
    let is = |branch: &'static str, dirty| {
        move |status: &CheckoutStatus| {
            let git = status.git.as_ref();
            git.is_some_and(|git| git.branch.as_deref() == Some(branch) && git.is_dirty == dirty)
        }
    };
    knows(&mut status, is("main", false)).await;

    // The daemon tells it by itself.
    std::fs::write(folder.join("a.txt"), "two\n").unwrap();
    knows(&mut status, is("main", true)).await;

    // What happens while nobody listens comes with the next connection.
    let lost = client.until(|status| status.state != State::Connected);
    tokio::join!(daemon.order("restart"), lost);
    git(&folder, &["checkout", "-q", "-b", "other"]);
    knows(&mut status, is("other", true)).await;

    // Throwing the change away waits for the status. As in the original, that can be an answer from
    // before the change if the client was asking already, so let that one come first.
    let settled = async {
        while status.shown().is_loading {
            status.changed().await.expect("an open client");
        }
    };
    tokio::time::timeout(PATIENCE, settled).await.unwrap();
    assert!(is("other", true)(&status.shown().value.unwrap()));
    let discard = Action::Discard(vec!["a.txt".into()]);
    checkout.run(discard).await.unwrap();
    assert!(is("other", false)(&status.shown().value.unwrap()));
    assert_eq!(checkout.progress().of(ActionKind::Discard), Done::Done);
    let failure = checkout.run(Action::Pull).await.unwrap_err();
    assert_ne!(failure.to_string(), "");

    drop((client, status));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn files_come_as_they_are() {
    let daemon = Daemon::start(None).await;
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-files-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("src")).unwrap();
    // More than one piece.
    let bytes: Vec<_> = (0..700_000_u32).flat_map(u32::to_le_bytes).collect();
    std::fs::write(folder.join("src/data.bin"), &bytes).unwrap();
    std::fs::write(folder.join("a.txt"), "é\n").unwrap();

    let client = daemon.client("reader", None);
    client.connect().await.unwrap();
    open_project(&client, &folder).await;
    let root = folder.to_str().unwrap();

    let listed = client.list_folder(root, ".").await.unwrap();
    let mut names: Vec<_> = listed.entries.iter().map(|entry| &*entry.name).collect();
    names.sort_unstable();
    assert_eq!(names, ["a.txt", "src"]);
    let missing = client.list_folder(root, "gone").await.unwrap_err();
    assert!(matches!(missing, Failure::Refused { .. }), "{missing}");

    let wanted = ReadFile::new(root, "src/data.bin");
    let Read::File(file) = client.read_file(wanted.clone()).await.unwrap() else {
        panic!("a file that nobody has yet");
    };
    assert!(*file.bytes == *bytes);
    assert_eq!(file.about.kind, FileKind::Binary);

    let mut again = wanted.clone();
    again.unless.clone_from(&file.about.revision);
    let same = client.read_file(again).await.unwrap();
    assert_eq!(same, Read::Same(file.about));
    let mut small = wanted;
    small.at_most = Some(1000);
    let too_large = client.read_file(small).await.unwrap_err();
    assert_eq!(too_large.to_string(), "File is too large to display");

    let wanted = ReadFile::new(root, "src/data.bin");
    let announced = client.announce(&wanted).await.unwrap();
    assert_eq!(announced.name.as_deref(), Some("data.bin"));
    let mut download = announced.fetch().await.unwrap();
    assert_eq!(download.size(), Some(bytes.len() as u64));
    let mut kept = vec![];
    while let Some(piece) = download.next().await.unwrap() {
        kept.extend(piece);
    }
    assert!(kept == bytes);
    let missing = client.announce(&ReadFile::new(root, "gone")).await;
    assert!(missing.is_err());

    let text = client.read_file(ReadFile::new(root, "a.txt")).await;
    let Read::File(text) = text.unwrap() else {
        panic!("a file that nobody has yet");
    };
    assert_eq!(
        (&*text.bytes, text.about.kind),
        ("é\n".as_bytes(), FileKind::Text)
    );

    drop(client);
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

/// Waits for the next thing that happens to a file.
async fn happens(news: &mut FileNews) -> FileEvent {
    let next = tokio::time::timeout(PATIENCE, news.next()).await;
    next.expect("something happens").expect("an open file")
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn open_files_follow_the_disk() {
    let mut daemon = Daemon::start(None).await;
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-open-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let on_disk = folder.join("a.txt");
    std::fs::write(&on_disk, "\u{feff}one").unwrap();

    let client = daemon.client("editor", None);
    client.connect().await.unwrap();
    open_project(&client, &folder).await;
    let (file, mut news) = client.open_file(folder.to_str().unwrap(), "a.txt");
    file.look(true);
    let FileEvent::Shown(ShownFile::Ready(about)) = happens(&mut news).await else {
        panic!("a file that is there");
    };
    assert_eq!((about.kind, about.size), (FileKind::Text, 6));
    assert_eq!(file.read_text().await.unwrap(), "one");

    // Its own version is shown, but it is no change by somebody else.
    file.write_text("two".into(), false).await.unwrap();
    assert_eq!(std::fs::read_to_string(&on_disk).unwrap(), "\u{feff}two");
    let shown = happens(&mut news).await;
    assert!(matches!(shown, FileEvent::Shown(_)), "{shown:?}");

    std::fs::write(&on_disk, "from outside").unwrap();
    while happens(&mut news).await != FileEvent::Changed {}
    let refused = file.write_text("three".into(), false).await;
    assert_eq!(refused, Err(Trouble::Changed));
    assert_eq!(std::fs::read_to_string(&on_disk).unwrap(), "from outside");

    // Writes wait while somebody holds them.
    let held = file.hold_writes();
    let write = file.write_text("four".into(), true);
    assert_eq!(std::fs::read(&on_disk).unwrap(), b"from outside");
    drop(held);
    write.await.unwrap();

    // What happens while nobody listens comes with the next connection.
    let lost = client.until(|status| status.state != State::Connected);
    tokio::join!(daemon.order("restart"), lost);
    std::fs::remove_file(&on_disk).unwrap();
    while happens(&mut news).await != FileEvent::Deleted {}

    drop(file);
    while tokio::time::timeout(PATIENCE, news.next())
        .await
        .unwrap()
        .is_some()
    {}
    drop(client);
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn folders_are_listed_and_changed() {
    let daemon = Daemon::start(None).await;
    let root = std::env::temp_dir().canonicalize().unwrap();
    let root = root.join(format!("paseo-client-folders-{}", std::process::id()));
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/a.txt"), "one").unwrap();

    let client = daemon.client("explorer", None);
    client.connect().await.unwrap();
    open_project(&client, &root).await;
    let folders = client.folders(root.to_str().unwrap());
    let names = |path: &str| -> Vec<String> {
        let shown = folders.shown();
        let entries = &shown.get(path).expect("a listed folder").entries;
        let mut names: Vec<_> = entries.iter().map(|entry| entry.name.clone()).collect();
        names.sort();
        names
    };
    assert!(matches!(folders.list("").await, Listed::Folder(_)));
    assert_eq!(names("."), ["docs"]);
    folders.list("docs").await;
    assert_eq!(names("docs"), ["a.txt"]);

    let create = |name: &str, kind| Change::Create {
        folder: "docs".into(),
        name: name.into(),
        kind,
    };
    let created = folders.change(&create("b.txt", EntryKind::File)).await;
    assert_eq!(created.unwrap(), "docs/b.txt");
    let created = folders.change(&create("more", EntryKind::Folder)).await;
    assert_eq!(created.unwrap(), "docs/more");
    assert!(root.join("docs/more").is_dir());
    let again = folders.change(&create("b.txt", EntryKind::File)).await;
    assert!(
        matches!(again, Err(NotChanged::Refused(Some(_)))),
        "{again:?}"
    );

    let rename = Change::Rename {
        path: "docs/b.txt".into(),
        name: "c.txt".into(),
    };
    assert_eq!(folders.change(&rename).await.unwrap(), "docs/c.txt");
    let copy = Change::Duplicate("docs/a.txt".into());
    let copy = folders.change(&copy).await.unwrap();
    assert_eq!(std::fs::read_to_string(root.join(&copy)).unwrap(), "one");
    let delete = Change::Delete("docs/a.txt".into());
    assert_eq!(folders.change(&delete).await.unwrap(), "docs/a.txt");
    let copy = copy.strip_prefix("docs/").unwrap();
    let mut left = [copy, "c.txt", "more"];
    left.sort_unstable();
    assert_eq!(names("docs"), left);

    let found = folders.search("c.txt", 100).await.unwrap();
    assert!(
        found.iter().any(|found| found.path == "docs/c.txt"),
        "{found:?}"
    );

    let gone = folders.list("gone").await;
    assert!(matches!(gone, Listed::Failed(_)), "{gone:?}");
    assert!(folders.shown().problem().is_some());
    let (old, ()) = tokio::join!(folders.list("docs"), async {
        folders.forget_all_but([".".to_owned()]);
    });
    assert_eq!(old, Listed::Outdated);
    assert_eq!(folders.shown().get("docs"), None);

    drop(client);
    std::fs::remove_dir_all(root).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn changes_are_put_aside_for_another_branch() {
    let daemon = Daemon::start(None).await;
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-branches-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let on_disk = folder.join("a.txt");
    git(&folder, &["init", "-q", "-b", "main"]);
    std::fs::write(&on_disk, "one\n").unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "-q", "-m", "first"]);
    git(&folder, &["checkout", "-q", "-b", "other"]);
    std::fs::write(&on_disk, "two\n").unwrap();
    git(&folder, &["commit", "-q", "-a", "-m", "second"]);

    let client = daemon.client("reader", None);
    client.connect().await.unwrap();
    let workspace = open_project(&client, &folder).await;
    let checkout = client.checkout(folder.to_str().unwrap());
    let mut status = checkout.status();
    let is_on = |branch: &'static str| {
        move |status: &CheckoutStatus| {
            let git = status.git.as_ref();
            git.is_some_and(|git| git.branch.as_deref() == Some(branch))
        }
    };
    knows(&mut status, is_on("other")).await;
    let mut branches = checkout.branches().await.unwrap();
    branches.sort_unstable();
    assert_eq!(branches, ["main", "other"]);
    let bases = checkout.bases("mai").await.unwrap();
    assert_eq!(bases, ["refs/heads/main"]);

    std::fs::write(&on_disk, "three\n").unwrap();
    // The daemon goes by what it knew of the folder last.
    let is_dirty = |status: &CheckoutStatus| status.git.as_ref().is_some_and(|git| git.is_dirty);
    knows(&mut status, is_dirty).await;
    let refused = checkout.switch("main").await;
    assert!(
        matches!(refused, Err(NotSwitched::Uncommitted(_))),
        "{refused:?}"
    );
    checkout.put_aside(Some("other")).await.unwrap();
    checkout.switch("main").await.unwrap();
    knows(&mut status, is_on("main")).await;
    assert_eq!(std::fs::read_to_string(&on_disk).unwrap(), "one\n");
    assert_eq!(checkout.stash_of("main").await.unwrap(), None);

    checkout.switch("other").await.unwrap();
    let stash = checkout.stash_of("other").await.unwrap();
    checkout.bring_back(stash.unwrap()).await.unwrap();
    assert_eq!(std::fs::read_to_string(&on_disk).unwrap(), "three\n");
    let missing = checkout.switch("missing").await;
    assert!(
        matches!(missing, Err(NotSwitched::Failed(_))),
        "{missing:?}"
    );

    // Only worktrees that Paseo made can have another base.
    let refused = checkout.set_base(&workspace, "refs/heads/main").await;
    assert_ne!(refused.unwrap_err().to_string(), "");

    drop((client, status));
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

    create_agent(&writer, &workspace, "echo", &folder).await;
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
async fn agents_are_archived_and_brought_back() {
    let daemon = Daemon::start(None).await;
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-agents-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let client = daemon.client("reader", None);
    let mut directory = client.directory();
    client.connect().await.unwrap();
    let workspace = open_project(&client, &folder).await;
    for _ in 0..2 {
        create_agent(&client, &workspace, "echo", &folder).await;
    }
    looks(&mut directory, |shown| shown.agents.iter().count() == 2).await;
    let agents: Vec<_> = (directory.shown().agents.iter())
        .map(|agent| agent.said.id.clone())
        .collect();
    let is_archived = |shown: &directory::Shown, id: &str| {
        let agent = shown.agents.get(id);
        agent.is_none_or(|agent| agent.said.archived_at.iter().flatten().next().is_some())
    };
    let wish = |id: &String, wanted| ArchiveWish::new(id, wanted);

    // It shows long before the daemon hears of it.
    let first = &agents[0];
    let was = directory.shown().agents.get(first).cloned().map(Arc::new);
    let archiving = client.archive(wish(first, Wanted::Archived));
    looks(&mut directory, |shown| {
        is_archived(shown, first) && shown.archiving.get(first) == Some(&Wanted::Archived)
    })
    .await;
    archiving.settled().await.unwrap();
    let shown = directory.shown();
    assert!(is_archived(&shown, first) && shown.archiving.is_empty());

    let back = ArchiveWish {
        was,
        ..wish(first, Wanted::Active)
    };
    client.archive(back).settled().await.unwrap();
    looks(&mut directory, |shown| {
        agents.iter().all(|id| !is_archived(shown, id))
    })
    .await;

    // A change of mind at once never gets to the daemon.
    let first_word = client.archive(wish(first, Wanted::Archived));
    let last_word = client.archive(wish(first, Wanted::Active));
    first_word.settled().await.unwrap();
    last_word.settled().await.unwrap();
    assert!(!is_archived(&directory.shown(), first));

    let all = agents.iter().map(|id| wish(id, Wanted::Archived));
    for archiving in client.archive_all(all) {
        archiving.settled().await.unwrap();
    }
    looks(&mut directory, |shown| {
        agents.iter().all(|id| is_archived(shown, id))
    })
    .await;

    let mut unknown = client.archive(wish(&"nobody".into(), Wanted::Active));
    let refused = unknown.next().await;
    assert!(
        matches!(refused, Some(WishNews::Refused(Failure::Refused { .. }))),
        "{refused:?}"
    );
    assert_eq!(unknown.next().await, None);

    drop((client, directory));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

/// What was said, by whom, in a chat without loose ends.
fn said(open: &OpenChat) -> Vec<(char, String)> {
    let rows = open.chat.rows.settled.iter().chain(&open.chat.rows.live);
    let rows = rows.filter_map(|row| match &row.content {
        Content::Prompt(prompt) => Some(('>', prompt.text.clone())),
        Content::Reply(reply) => Some(('<', reply.text.clone())),
        _ => None,
    });
    rows.collect()
}

/// Waits until the chat is up to date and all of this was said in it.
async fn tells(chats: &mut FollowedChats, agent: &str, prompts: &[&str]) {
    let wanted: Vec<_> = (prompts.iter())
        .flat_map(|text| [('>', (*text).to_owned()), ('<', format!("echo: {text}"))])
        .collect();
    let is_there = |shown: &chats::Shown| {
        let chat = shown.get(agent);
        let ready = chat.filter(|chat| chat.status == chats::Status::Ready);
        let open = ready.and_then(|chat| chat.open.as_deref());
        open.is_some_and(|open| open.is_synced && said(open) == wanted)
    };
    chats_look(chats, is_there).await;
}

async fn chats_look(chats: &mut FollowedChats, looks: impl Fn(&chats::Shown) -> bool) {
    let done = async {
        while !looks(&chats.shown()) {
            chats.changed().await.expect("an open client");
        }
    };
    let done = tokio::time::timeout(PATIENCE, done).await;
    done.unwrap_or_else(|_| panic!("{:?}", chats.shown()));
}

async fn create_agent(client: &Client, workspace: &str, provider: &str, folder: &Path) {
    let create = json!({
        "type": "create_agent_request", "requestId": "create", "workspaceId": workspace,
        "config": { "provider": provider, "cwd": folder },
    });
    let create = serde_json::from_value(create).unwrap();
    client.tell(create).await.unwrap();
}

async fn prompt(client: &Client, agent: &str, text: &str) {
    let send = json!({
        "type": "send_agent_message_request", "requestId": "", "agentId": agent, "text": text,
    });
    let send: SendAgentMessageRequest = serde_json::from_value(send).unwrap();
    let sent = client.ask(send).await.unwrap();
    assert!(sent.payload.accepted, "{sent:?}");
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_chat_stays_up_to_date() {
    let mut daemon = Daemon::start(None).await;
    let client = daemon.client("reader", None);
    let mut directory = client.directory();
    let mut chats = client.chats();
    let viewer = client.viewer();
    client.connect().await.unwrap();

    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-chat-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let writer = daemon.client("writer", None);
    writer.connect().await.unwrap();
    let workspace = open_project(&writer, &folder).await;
    create_agent(&writer, &workspace, "echo", &folder).await;
    looks(&mut directory, |shown| shown.agents.iter().count() == 1).await;
    let shown = directory.shown();
    let agent = shown.agents.iter().next().unwrap().said.id.clone();

    // One comes as a page, and the next one while it is shown.
    prompt(&writer, &agent, "one").await;
    viewer.show([agent.clone()]);
    tells(&mut chats, &agent, &["one"]).await;
    prompt(&writer, &agent, "two").await;
    tells(&mut chats, &agent, &["one", "two"]).await;

    // The daemon starts the agent's program again. The stand-in knows nothing of the chat then, so the histories differ, and
    // the daemon keeps its own.
    assert_eq!(client.reload_agent(&agent).await, Ok(true));
    tells(&mut chats, &agent, &["one", "two"]).await;
    client.rename_agent(&agent, "Echo").await.unwrap();
    let renamed = |shown: &directory::Shown| {
        let echo = shown.agents.get(&agent);
        echo.is_some_and(|echo| echo.said.title.as_deref() == Some("Echo"))
    };
    looks(&mut directory, renamed).await;

    // A chat that nobody looks at any more stays up to date, also over a lost connection.
    drop(viewer);
    client.set_reconnects(false);
    let lost = client.until(|status| status.state != State::Connected);
    tokio::join!(daemon.order("restart"), lost);
    writer.connect().await.unwrap();
    prompt(&writer, &agent, "three").await;
    client.connect().await.unwrap();
    tells(&mut chats, &agent, &["one", "two", "three"]).await;

    // Its tab closes. The rows stay, but nothing new comes.
    client.keep_open([]);
    prompt(&writer, &agent, "four").await;
    let reopened = client.viewer();
    reopened.show([agent.clone()]);
    tells(&mut chats, &agent, &["one", "two", "three", "four"]).await;

    drop((client, writer));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

/// The first time, nobody knows which daemon it is before it answers.
#[tokio::test]
#[ignore = "needs the original daemon"]
async fn what_a_new_daemon_told_can_be_kept_later() {
    let daemon = Daemon::start(None).await;
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-later-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let hosts = || ["srv_parity".to_owned()];
    let file = folder.join("kept.db");
    let writer = daemon.client("writer", None);
    writer.connect().await.unwrap();
    let workspace = open_project(&writer, &folder).await;
    create_agent(&writer, &workspace, "echo", &folder).await;

    let shelf = Shelf::in_file(&file, hosts()).unwrap();
    let client = daemon.client("reader", None);
    let mut directory = client.directory();
    client.connect().await.unwrap();
    let has_agent = |shown: &directory::Shown| shown.agents.iter().count() == 1;
    looks(&mut directory, has_agent).await;
    client.keep_in(shelf.of("srv_parity"));
    // It is told after that, so the client heard of the store when this is answered.
    client.measure(PATIENCE).await.unwrap();
    shelf.flush().await.unwrap();
    drop((directory, client, shelf));

    let shelf = Shelf::in_file(&file, hosts()).unwrap();
    let client = Client::start_kept(daemon.settings("reader", None), shelf.of("srv_parity"));
    let mut directory = client.directory();
    // It isn't up to date, because the client does not connect.
    let kept = async {
        while !has_agent(&directory.shown()) {
            directory.changed().await.expect("an open client");
        }
    };
    tokio::time::timeout(PATIENCE, kept)
        .await
        .expect("it was kept");
    assert!(directory.shown().workspaces.get(&workspace).is_some());

    drop((directory, client, writer, shelf));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

/// All windows of the app have the same name, so for the daemon they are one client.
#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_window_goes_on_when_another_one_closes() {
    let daemon = Daemon::start(None).await;
    let window = |ids: &'static str| {
        let mut settings = daemon.settings("app", None);
        let mut id = 0;
        settings.new_id = Box::new(move || {
            id += 1;
            format!("{ids}-{id}")
        });
        Client::start_with(settings)
    };
    let (one, two) = (window("one"), window("two"));
    let (mut directory, mut others) = (one.directory(), two.directory());
    let (mut chats, mut other_chats) = (one.chats(), two.chats());
    let (viewer, other_viewer) = (one.viewer(), two.viewer());
    one.connect().await.unwrap();
    two.connect().await.unwrap();

    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-windows-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let writer = daemon.client("writer", None);
    writer.connect().await.unwrap();
    let workspace = open_project(&writer, &folder).await;
    create_agent(&writer, &workspace, "echo", &folder).await;
    looks(&mut directory, |shown| shown.agents.iter().count() == 1).await;
    let shown = directory.shown();
    let shared = shown.agents.iter().next().unwrap().said.id.clone();
    create_agent(&writer, &workspace, "echo", &folder).await;
    looks(&mut others, |shown| shown.agents.iter().count() == 2).await;
    let shown = others.shown();
    let mut ids = shown.agents.iter().map(|agent| agent.said.id.clone());
    let own = ids.find(|id| *id != shared).unwrap();

    // Both look at one chat, and the second window goes on to another one.
    viewer.show([shared.clone()]);
    other_viewer.show([shared.clone()]);
    prompt(&writer, &shared, "one").await;
    tells(&mut chats, &shared, &["one"]).await;
    tells(&mut other_chats, &shared, &["one"]).await;
    other_viewer.show([own.clone()]);
    two.keep_open([own.clone()]);
    prompt(&writer, &own, "there").await;
    tells(&mut other_chats, &own, &["there"]).await;
    prompt(&writer, &shared, "two").await;
    tells(&mut chats, &shared, &["one", "two"]).await;

    two.close();
    two.until(|status| status.state == State::Closed).await;
    prompt(&writer, &shared, "three").await;
    tells(&mut chats, &shared, &["one", "two", "three"]).await;
    create_agent(&writer, &workspace, "echo", &folder).await;
    looks(&mut directory, |shown| shown.agents.iter().count() == 3).await;

    drop((one, writer));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn what_was_kept_shows_before_the_daemon_answers() {
    let daemon = Daemon::start(None).await;
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-kept-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let hosts = || ["srv_parity".to_owned()];
    let file = folder.join("kept.db");
    let writer = daemon.client("writer", None);
    writer.connect().await.unwrap();
    let workspace = open_project(&writer, &folder).await;
    create_agent(&writer, &workspace, "echo", &folder).await;

    let shelf = Shelf::in_file(&file, hosts()).unwrap();
    let client = Client::start_kept(daemon.settings("reader", None), shelf.of("srv_parity"));
    let mut directory = client.directory();
    let mut chats = client.chats();
    client.connect().await.unwrap();
    looks(&mut directory, |shown| shown.agents.iter().count() == 1).await;
    let shown = directory.shown();
    let agent = shown.agents.iter().next().unwrap().said.id.clone();
    prompt(&writer, &agent, "one").await;
    let viewer = client.viewer();
    viewer.show([agent.clone()]);
    tells(&mut chats, &agent, &["one"]).await;
    // The end of the turn comes a moment later.
    let is_idle = |shown: &directory::Shown| {
        let agent = shown.agents.iter().next();
        agent.is_some_and(|agent| agent.said.status == AgentStatus::Idle)
    };
    looks(&mut directory, is_idle).await;
    shelf.flush().await.unwrap();
    drop((viewer, directory, chats, client, shelf));

    // The app starts again. At first it is not connected.
    prompt(&writer, &agent, "two").await;
    let shelf = Shelf::in_file(&file, hosts()).unwrap();
    let client = Client::start_kept(daemon.settings("reader", None), shelf.of("srv_parity"));
    let mut directory = client.directory();
    let mut chats = client.chats();
    let viewer = client.viewer();
    viewer.show([agent.clone()]);
    let is_kept = |shown: &chats::Shown| {
        let open = shown.get(&agent).and_then(|chat| chat.open.as_deref());
        open.is_some_and(|open| said(open).len() == 2)
    };
    chats_look(&mut chats, is_kept).await;
    let shown = directory.shown();
    assert_eq!(shown.agents.iter().count(), 1);
    assert!(shown.workspaces.get(&workspace).is_some());

    client.connect().await.unwrap();
    tells(&mut chats, &agent, &["one", "two"]).await;
    looks(&mut directory, is_idle).await;

    drop((viewer, directory, chats, client, writer, shelf));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

/// Waits until the queue has these prompts, and says whether they are held back.
async fn waits(queue: &mut Queue, prompts: &[&str]) -> bool {
    let done = async {
        loop {
            let shown = queue.shown();
            if let Some(list) = shown.list.filter(|_| shown.status == Status::Ready)
                && list.items().iter().map(|item| &item.text).eq(prompts)
            {
                return list.about().held;
            }
            queue.changed().await.expect("an open client");
        }
    };
    let done = tokio::time::timeout(PATIENCE, done).await;
    done.unwrap_or_else(|_| panic!("{:?}", queue.shown()))
}

fn draft(text: &str) -> Draft {
    Draft {
        text: text.into(),
        ..Draft::default()
    }
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn prompts_go_now_or_later() {
    let daemon = Daemon::start(None).await;
    let client = daemon.client("writer", None);
    let mut directory = client.directory();
    let mut chats = client.chats();
    let viewer = client.viewer();
    client.connect().await.unwrap();
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-prompts-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let workspace = open_project(&client, &folder).await;
    create_agent(&client, &workspace, "patient", &folder).await;
    looks(&mut directory, |shown| shown.agents.iter().count() == 1).await;
    let shown = directory.shown();
    let agent = shown.agents.iter().next().unwrap().said.id.clone();
    viewer.show([agent.clone()]);
    let is_working = |shown: &directory::Shown| {
        let agent = shown.agents.get(&agent);
        Activity::of(agent, None).is_working
    };

    // The agent works until somebody stops it. Meanwhile, other prompts wait.
    let interrupt = ActiveTurnBehavior::Interrupt;
    let sent = client.send_prompt(&agent, draft("wait"), interrupt).await;
    assert_eq!(sent.map(|sent| sent.waits), Ok(false));
    looks(&mut directory, is_working).await;
    let mut queue = client.queue(&agent);
    waits(&mut queue, &[]).await;
    for text in ["one", " two ", "three", "  "] {
        client.queue_prompt(&agent, draft(text)).await.unwrap();
    }
    assert!(!waits(&mut queue, &["one", "two", "three"]).await);
    let ids: Vec<_> = {
        let list = queue.shown().list.unwrap();
        list.items().iter().map(|item| item.id.clone()).collect()
    };
    let back = queue.withdraw(&ids[1], Shows::AtOnce).await;
    assert_eq!(back.unwrap().unwrap().unwrap().text, "two");
    waits(&mut queue, &["one", "three"]).await;
    assert_eq!(queue.withdraw(&ids[1], Shows::AtOnce).await, None);

    // After a stop, the others are held back until the user sends something.
    client.stop_agent(&agent).await.unwrap();
    looks(&mut directory, |shown| !is_working(shown)).await;
    assert!(waits(&mut queue, &["one", "three"]).await);
    let sent = queue.promote(&ids[2], interrupt).await;
    assert_eq!(sent, Some(Ok(Ok(()))));
    // The daemon joins those that wait into one turn, in their order.
    let texts = |shown: &chats::Shown, who: char| -> Vec<String> {
        let open = shown.get(&agent).and_then(|chat| chat.open.clone());
        let said = open.map(|open| said(&open)).unwrap_or_default();
        let by = said.into_iter().filter(|(by, _)| *by == who);
        by.map(|(_, text)| text).collect()
    };
    let is_joined = |shown: &chats::Shown| {
        let replies = texts(shown, '<');
        texts(shown, '>') == ["wait", "one", "three"]
            && replies.len() == 2
            && replies[1].starts_with("echo: one")
            && replies[1].contains("three")
    };
    chats_look(&mut chats, is_joined).await;
    waits(&mut queue, &[]).await;

    // Pictures and files go first, in pieces.
    let picture = Picture {
        id: "picture".into(),
        name: None,
        mime: "image/png".into(),
        bytes: vec![7; 300_000].into(),
    };
    let notes = File {
        name: "notes.txt".into(),
        mime: "text/plain".into(),
        bytes: vec![].into(),
    };
    let notes = client.attach_files(vec![notes]).await.unwrap();
    assert_eq!((notes[0].size, &*notes[0].file_name), (0, "notes.txt"));
    let seen = Draft {
        pictures: vec![picture],
        ..draft("look")
    };
    client.send_prompt(&agent, seen, interrupt).await.unwrap();
    let is_seen = |shown: &chats::Shown| {
        let replies = texts(shown, '<');
        let last = replies.last().map_or("", String::as_str);
        last.contains("look") && last.contains("[image/png, 300000 bytes]")
    };
    chats_look(&mut chats, is_seen).await;

    // What the daemon does not take goes from the chat again.
    let sent = client.send_prompt("nobody", draft("hi"), interrupt).await;
    assert!(matches!(sent.unwrap_err().failure, Failure::Refused { .. }));
    client
        .queue_prompt("nobody", draft("hi"))
        .await
        .unwrap_err();
    let gone = chats
        .shown()
        .get("nobody")
        .and_then(|chat| chat.open.clone());
    assert!(gone.is_none_or(|open| said(&open).is_empty()));

    drop((queue, viewer, client));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

/// Waits until this provider is ready. No real provider may be on, or its program would start.
async fn ready(providers: &mut Providers, id: &str) -> ProviderSnapshotEntry {
    let ready = async {
        loop {
            let catalog = providers.changed().await.expect("an open client").unwrap();
            for entry in catalog.iter().filter(|entry| entry.enabled != Some(false)) {
                let stand_ins = ["mock", "mock-slow", "echo", "patient", "importing"];
                assert!(
                    stand_ins.contains(&&*entry.provider),
                    "{} is on",
                    entry.provider
                );
            }
            let own = catalog.iter().find(|entry| entry.provider == id);
            if let Some(own) = own.filter(|own| own.status == ProviderSnapshotEntryStatus::Ready) {
                return own.clone();
            }
        }
    };
    let ready = tokio::time::timeout(PATIENCE, ready).await;
    ready.expect("a provider that is ready")
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn an_agent_gets_another_model_and_mode() {
    let daemon = Daemon::start(None).await;
    let client = daemon.client("chooser", None);
    let mut directory = client.directory();
    client.connect().await.unwrap();
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-choices-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let workspace = open_project(&client, &folder).await;
    create_agent(&client, &workspace, "mock", &folder).await;
    looks(&mut directory, |shown| shown.agents.iter().count() == 1).await;
    let shown = directory.shown();
    let agent = shown.agents.iter().next().unwrap().said.id.clone();

    let own = ready(&mut client.providers(folder.to_str()), "mock").await;
    let modes: Vec<_> = own.modes.iter().flatten().map(|mode| &*mode.id).collect();
    assert_eq!(modes, ["load-test", "approval-test"]);
    let models = own.models.unwrap();
    let slow = models.iter().find(|model| model.id == "ten-second-stream");
    let levels = slow.and_then(|model| model.thinking_options.as_ref());
    assert!(levels.unwrap().iter().any(|level| level.id == "high"));
    // The catalog for another folder is the same, so only its name comes.
    let again = ready(&mut client.providers(None), "mock").await;
    assert_eq!(again.models.as_ref(), Some(&models));

    // One after the other, but all of them show at once.
    let choose = |choice| client.choose(&agent, choice);
    let chosen = tokio::join!(
        choose(Choice::Model("ten-second-stream".into())),
        choose(Choice::Mode("approval-test".into())),
        choose(Choice::Thinking("high".into())),
    );
    assert_eq!(chosen, (Ok(None), Ok(None), Ok(None)));
    let has_all = |agent: &AgentSnapshotPayload| {
        agent.model.as_deref() == Some("ten-second-stream")
            && agent.current_mode_id.as_deref() == Some("approval-test")
            && agent.thinking_option_id == Some(Some("high".into()))
    };
    let shown = directory.shown();
    let said = &shown.agents.get(&agent).unwrap().said;
    assert!(has_all(&shown.wanted.of(said)));
    looks(&mut directory, |shown| {
        has_all(&shown.agents.get(&agent).unwrap().said)
    })
    .await;

    drop(client);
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

/// A terminal as a client sees it, without its screen.
struct Viewer {
    client: Client,
    session: Session,
    subscription: Option<Subscription<SubscribeTerminalRequest>>,
    modes: ModeTracker,
    replayed: Option<Size>,
    output: String,
}

const IN_USE: session::Place = session::Place {
    open: true,
    shown: true,
    focused: true,
};

impl Viewer {
    /// Its user uses the terminal, or only sees it.
    async fn new(client: &Client, terminal: &TerminalId, size: Size, is_used: bool) -> Self {
        let colors = json!({ "foreground": "#ffffff", "background": "#000000" });
        let colors = serde_json::from_value(colors).unwrap();
        let mut viewer = Self {
            client: client.clone(),
            session: Session::new(terminal.clone(), colors, 100),
            subscription: None,
            modes: ModeTracker::default(),
            replayed: None,
            output: String::new(),
        };
        let place = session::Place {
            focused: is_used,
            ..IN_USE
        };
        let orders = viewer.session.moved(place);
        viewer.obey(orders).await;
        viewer.connect().await;
        let orders = viewer.session.measured(size);
        viewer.obey(orders).await;
        viewer
    }

    async fn connect(&mut self) {
        let status = self.client.status();
        let connected = status.server.filter(|_| status.state == State::Connected);
        let orders = self.session.connected(connected.map(|server| Abilities {
            restores: server.can("terminal-restore-modes"),
            owns_sizes: server.can("terminal-size-ownership"),
            owns_colors: server.can("terminal-palette-ownership"),
        }));
        self.obey(orders).await;
    }

    async fn obey(&mut self, orders: Vec<Order>) {
        for order in orders {
            match order {
                Order::Tell(message) => self.client.tell(message).await.unwrap(),
                Order::Attach(request) => self.subscription = Some(self.client.subscribe(request)),
                Order::Detach => self.subscription = None,
                Order::Clear => self.output.clear(),
                Order::ClaimSize => {}
            }
        }
    }

    /// Takes what comes until all is as wanted.
    async fn until(&mut self, wanted: impl Fn(&Self) -> bool) {
        let done = async {
            while !wanted(self) {
                let subscription = self.subscription.as_mut().expect("a terminal to follow");
                match subscription.next().await.expect("an open client") {
                    Ok(event) => self.take(event).await,
                    Err(Failure::Refused { error, .. }) => {
                        let orders = self.session.failed(error);
                        self.obey(orders).await;
                    }
                    Err(failure) => panic!("{failure}"),
                }
            }
        };
        let done = tokio::time::timeout(PATIENCE, done).await;
        done.unwrap_or_else(|_| panic!("{:?} {:?}", self.session.state(), self.output));
    }

    async fn take(&mut self, event: Event<SubscribeTerminalRequest>) {
        let orders = match event {
            Event::Snapshot(answer) => self.session.answered(&answer.payload),
            Event::Update(message) => match &*message {
                SessionOutboundMessage::TerminalStreamExit(exit) => {
                    self.session.ended(&exit.payload)
                }
                _ => vec![],
            },
            Event::Bytes(frame) => {
                for event in self.session.read(&frame) {
                    match event {
                        Screen::ReplayBegins(size) => {
                            self.modes.reset();
                            self.output.clear();
                            self.replayed = size;
                        }
                        Screen::Output(bytes) | Screen::Replay(bytes) => {
                            self.modes.feed(bytes);
                            self.output += &String::from_utf8_lossy(bytes);
                        }
                        Screen::ReplayEnds => {}
                    }
                }
                vec![]
            }
        };
        self.obey(orders).await;
    }

    async fn press(&mut self, key: Key, modifiers: Modifiers) {
        let press = Press {
            key,
            modifiers,
            text: None,
        };
        let situation = Situation {
            system: System::Other,
            modes: self.modes.modes(),
            held: Held::default(),
            has_selection: false,
        };
        let Reaction::Send(input) = react(press, situation) else {
            panic!("{key:?} sends nothing");
        };
        let input = self.session.input(input);
        self.obey(input.into_iter().collect()).await;
    }
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_terminal_takes_keys_and_comes_back_whole() {
    let mut daemon = Daemon::start(None).await;
    let client = daemon.client("terminal", None);
    client.connect().await.unwrap();
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-terminal-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let workspace = open_project(&client, &folder).await;
    // It asks for application cursor keys, and then shows what it gets.
    let program = r"stty raw -echo; printf '\033[?1hready'; exec cat -v";
    let place = Place {
        workspace,
        folder: folder.to_str().unwrap().into(),
    };
    let start = |program: &str| {
        let new = NewTerminal {
            command: Some("/bin/sh".into()),
            args: Some(vec!["-c".into(), program.into()]),
            ..NewTerminal::default()
        };
        let (client, place) = (client.clone(), place.clone());
        async move {
            let made = client.create_terminal(&place, new).await.unwrap();
            TerminalId(made.unwrap().id)
        }
    };
    let terminal = start(program).await;

    let size = |rows, columns| Size::new(rows, columns).unwrap();
    let mut viewer = Viewer::new(&client, &terminal, size(30, 100), true).await;
    viewer.until(|viewer| viewer.output.contains("ready")).await;
    assert_eq!(viewer.replayed, Some(size(30, 100)));
    let control = Modifiers {
        control: true,
        ..Modifiers::NONE
    };
    viewer.press(Key::Up, Modifiers::NONE).await;
    viewer.press(Key::Up, control).await;
    viewer.press(Key::Char('a'), control).await;
    let shown = "^[OA^[[1;5A^A";
    viewer.until(|viewer| viewer.output.contains(shown)).await;

    // Each one hears only of its own terminal, also over one connection.
    let beside = start("echo beside; exec cat").await;
    let mut beside = Viewer::new(&client, &beside, size(30, 100), false).await;
    let hears = |viewer: &Viewer| viewer.output.contains("beside");
    beside.until(hears).await;
    viewer.press(Key::Char('b'), control).await;
    let shown = format!("{shown}^B");
    viewer.until(|viewer| viewer.output.contains(&shown)).await;
    assert!(!beside.output.contains(&shown) && !hears(&viewer));

    // Another client that only updates does not change the size, and one that claims does.
    let other = daemon.client("other", None);
    other.connect().await.unwrap();
    for (rows, intent, now) in [
        (10, SizeIntent::Update, size(30, 100)),
        (20, SizeIntent::Claim, size(20, 90)),
    ] {
        let resize = terminal.resize(size(rows, 90), intent);
        other.tell(resize).await.unwrap();
        viewer = Viewer::new(&other, &terminal, size(5, 40), false).await;
        viewer.until(|viewer| viewer.output.contains(&shown)).await;
        assert_eq!(viewer.replayed, Some(now));
        assert!(viewer.modes.modes().application_cursor);
    }

    // The user leaves the workspace and comes back.
    for place in [session::Place::default(), IN_USE] {
        let orders = viewer.session.moved(place);
        viewer.obey(orders).await;
        viewer.output.clear();
    }
    viewer.until(|viewer| viewer.output.contains(&shown)).await;
    // It is the one in use now.
    assert_eq!(viewer.replayed, Some(size(5, 40)));

    other.close_terminal(&terminal.0).await.unwrap();
    let is = |viewer: &Viewer, state| viewer.session.state() == Some(&state);
    viewer
        .until(|viewer| is(viewer, attachment::State::Exited))
        .await;

    let lost = client.until(|status| status.state != State::Connected);
    tokio::join!(daemon.order("restart"), lost);
    beside.connect().await;
    assert_eq!(beside.session.state(), None);
    client.connect().await.unwrap();
    beside.connect().await;
    // It is drawn anew, so it is not followed before it has a size again.
    assert!(beside.subscription.is_none());
    let orders = beside.session.measured(size(30, 100));
    beside.obey(orders).await;
    // This daemon ended all terminals before it stopped.
    let gone = attachment::State::Failed("Terminal not found".into());
    beside.until(|viewer| is(viewer, gone.clone())).await;

    drop((client, other));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

/// Waits until the list is up to date and looks like this.
async fn lists(terminals: &mut WorkspaceTerminals, looks: impl Fn(&List) -> bool) {
    let done = async {
        let is_done = |list: List| list.progress == Progress::Ready && looks(&list);
        while !is_done(terminals.shown()) {
            terminals.changed().await.expect("an open client");
        }
    };
    let done = tokio::time::timeout(PATIENCE, done).await;
    done.unwrap_or_else(|_| panic!("{:?}", terminals.shown()));
}

/// Without the titles, because programs change them.
fn names(list: &List) -> Vec<&str> {
    list.terminals.iter().map(|one| &*one.name).collect()
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn the_terminals_of_a_workspace_follow_the_daemon() {
    let mut daemon = Daemon::start(None).await;
    let client = daemon.client("reader", None);
    let writer = daemon.client("writer", None);
    client.connect().await.unwrap();
    writer.connect().await.unwrap();
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-terminals-{}", std::process::id()));
    let mut places = vec![];
    for name in ["here", "there"] {
        let folder = folder.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        places.push(Place {
            workspace: open_project(&client, &folder).await,
            folder: folder.to_str().unwrap().into(),
        });
    }
    let [here, there] = [&places[0], &places[1]];
    let mut terminals = client.terminals(here.clone());
    lists(&mut terminals, |list| list.terminals.is_empty()).await;

    let program = |name: &str| NewTerminal {
        name: Some(name.into()),
        command: Some("/bin/cat".into()),
        ..NewTerminal::default()
    };
    // Somebody else makes these.
    writer.create_terminal(there, program("no")).await.unwrap();
    let first = writer.create_terminal(here, program("one")).await.unwrap();
    let first = first.unwrap().id;
    lists(&mut terminals, |list| names(list) == ["one"]).await;
    let second = client.create_terminal(here, program("two")).await.unwrap();
    let second = second.unwrap().id;
    // It shows at once.
    lists(&mut terminals, |list| list.get(&second).is_some()).await;
    lists(&mut terminals, |list| names(list) == ["one", "two"]).await;

    fn label<'a>(list: &'a List, id: &str) -> Option<&'a str> {
        list.get(id)?.label()
    }
    writer.rename_terminal(&first, " Mine ").await.unwrap();
    lists(&mut terminals, |list| label(list, &first) == Some("Mine")).await;
    let missing = client.rename_terminal("missing", "Mine").await;
    assert!(
        matches!(missing, Err(Failure::Refused { .. })),
        "{missing:?}"
    );

    client.close_terminal(&second).await.unwrap();
    lists(&mut terminals, |list| names(list) == ["one"]).await;

    // Right after, before the daemon is back and tells what it has then.
    let lost = async {
        let lost = client.until(|status| status.state != State::Connected);
        lost.await;
        terminals.shown()
    };
    let (_, shown) = tokio::join!(daemon.order("restart"), lost);
    // It stays to see meanwhile, and what comes later is heard again.
    assert_eq!(names(&shown), ["one"]);
    writer.connect().await.unwrap();
    let mut news = vec![];
    for name in ["new", "newer", "newest"] {
        let made = writer.create_terminal(here, program(name)).await.unwrap();
        news.push(made.unwrap().id);
    }
    lists(&mut terminals, |list| names(list).contains(&"newest")).await;

    // The one who did not close them hears of it from the daemon.
    writer.close_terminals(news.split_off(1)).await.unwrap();
    lists(&mut terminals, |list| {
        let names = names(list);
        names.contains(&"new") && !names.iter().any(|name| name.starts_with("newe"))
    })
    .await;

    drop((terminals, client, writer));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

/// What the daemon says of the only script of the only workspace.
fn script(shown: &directory::Shown) -> Option<&WorkspaceScriptPayload> {
    let workspace = shown.workspaces.iter().next()?;
    workspace.scripts.iter().flatten().next()
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_script_starts_and_stops() {
    let daemon = Daemon::start(None).await;
    let client = daemon.client("reader", None);
    client.connect().await.unwrap();
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-scripts-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let config = r#"{ "scripts": { "web": { "type": "service", "command": "exec cat" } } }"#;
    std::fs::write(folder.join("paseo.json"), config).unwrap();
    let place = Place {
        workspace: open_project(&client, &folder).await,
        folder: folder.to_str().unwrap().into(),
    };
    let mut terminals = client.terminals(place.clone());
    let mut directory = client.directory();
    let stopped = |shown: &directory::Shown| {
        script(shown).is_some_and(|own| own.lifecycle == WorkspaceScriptLifecycle::Stopped)
    };
    looks(&mut directory, stopped).await;

    let started = client.start_script(&place.workspace, "web").await.unwrap();
    let id = started.expect("it runs in a terminal");
    lists(&mut terminals, |list| list.get(&id).is_some()).await;
    looks(&mut directory, |shown| {
        script(shown).is_some_and(|own| {
            own.lifecycle == WorkspaceScriptLifecycle::Running
                && own.terminal_id == Some(Some(id.clone()))
                && own.port.is_some()
        })
    })
    .await;

    client.stop_script("web", &id).await.unwrap();
    looks(&mut directory, stopped).await;
    lists(&mut terminals, |list| list.terminals.is_empty()).await;

    let missing = client.start_script(&place.workspace, "missing").await;
    assert!(
        matches!(&missing, Err(Failure::Refused { error, .. }) if error.contains("missing")),
        "{missing:?}"
    );
    drop((terminals, directory, client));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn the_settings_of_the_daemon_follow_each_change() {
    let mut daemon = Daemon::start(None).await;
    let client = daemon.client("reader", None);
    let writer = daemon.client("writer", None);
    client.connect().await.unwrap();
    writer.connect().await.unwrap();
    let mut settings = client.daemon_config();
    let archives = |shown: &DaemonSettings| shown.config.as_ref()?.auto_archive_after_merge;
    until(&mut settings, |shown| archives(shown) == Some(false)).await;

    let change = |archives: bool| SetDaemonConfigRequestMessage {
        r#type: Default::default(),
        request_id: String::new(),
        config: serde_json::from_value(json!({ "autoArchiveAfterMerge": archives })).unwrap(),
    };
    writer.ask(change(true)).await.unwrap();
    until(&mut settings, |shown| archives(shown) == Some(true)).await;

    let lost = client.until(|status| status.state != State::Connected);
    tokio::join!(daemon.order("restart"), lost);
    assert_eq!(archives(&settings.shown()), Some(true), "it stays to see");
    writer.connect().await.unwrap();
    writer.ask(change(false)).await.unwrap();
    until(&mut settings, |shown| archives(shown) == Some(false)).await;

    // Neither of two changes at once undoes the other.
    let add = |name: &'static str| {
        client.change_daemon_config(move |config| {
            let profiles = config.terminal_profiles.iter().flatten();
            let mut all: Vec<_> = profiles.map(|one| json!(one)).collect();
            all.push(json!({ "id": name, "name": name, "command": name }));
            serde_json::from_value(json!({ "terminalProfiles": all })).ok()
        })
    };
    let (one, two) = tokio::join!(add("one"), add("two"));
    assert_eq!((one.unwrap(), two.unwrap()), (true, true));
    let shown = settings.shown().config.unwrap();
    let names = shown.terminal_profiles.iter().flatten().map(|one| &*one.id);
    assert_eq!(names.rev().take(2).collect::<Vec<_>>(), ["two", "one"]);

    drop((settings, client, writer));
    daemon.end().await;
}

async fn until(settings: &mut FollowedConfig, looks: impl Fn(&DaemonSettings) -> bool) {
    let done = async {
        while !looks(&settings.shown()) {
            settings.changed().await.expect("an open client");
        }
    };
    let done = tokio::time::timeout(PATIENCE, done).await;
    done.unwrap_or_else(|_| panic!("{:?}", settings.shown()));
}

/// A connection to the daemon that breaks when the test wants it.
struct Line {
    address: String,
    breaks: watch::Sender<Option<Breaks>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Breaks {
    /// Before the next word of the client arrives.
    BeforeRequest,
    /// Before the next word of the daemon arrives, so it has done what it was asked.
    BeforeAnswer,
}

impl Line {
    async fn to(daemon: &Daemon) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let target = daemon.address.split('/').nth(2).unwrap().to_owned();
        let address = daemon
            .address
            .replace(&target, &format!("127.0.0.1:{port}"));
        let (breaks, _) = watch::channel(None);
        let shared = breaks.clone();
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let daemon = TcpStream::connect(&target).await.unwrap();
                tokio::spawn(carry(client, daemon, shared.clone()));
            }
        });
        Self { address, breaks }
    }

    fn break_once(&self, when: Breaks) {
        self.breaks.send_replace(Some(when));
    }

    fn is_broken(&self) -> bool {
        self.breaks.borrow().is_none()
    }
}

async fn carry(client: TcpStream, daemon: TcpStream, breaks: watch::Sender<Option<Breaks>>) {
    let (from_client, to_client) = client.into_split();
    let (from_daemon, to_daemon) = daemon.into_split();
    // The end of one drops both, which ends the connection on both sides.
    tokio::select! {
        () = carry_until(from_client, to_daemon, Breaks::BeforeRequest, &breaks) => {}
        () = carry_until(from_daemon, to_client, Breaks::BeforeAnswer, &breaks) => {}
    }
}

async fn carry_until(
    mut from: OwnedReadHalf,
    mut to: OwnedWriteHalf,
    end: Breaks,
    breaks: &watch::Sender<Option<Breaks>>,
) {
    let mut bytes = vec![0; 65536];
    while let Ok(count @ 1..) = from.read(&mut bytes).await {
        let ends = breaks.send_if_modified(|breaks| {
            let ends = *breaks == Some(end);
            if ends {
                *breaks = None;
            }
            ends
        });
        if ends || to.write_all(&bytes[..count]).await.is_err() {
            return;
        }
    }
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn an_agent_starts_once_whatever_happens() {
    let daemon = Daemon::start(None).await;
    let line = Line::to(&daemon).await;
    let watcher = daemon.client("watcher", None);
    let mut directory = watcher.directory();
    watcher.connect().await.unwrap();
    let mut settings = daemon.settings("starter", None);
    settings.address = line.address.parse().unwrap();
    let client = Client::start_with(settings);
    let mut chats = client.chats();
    let viewer = client.viewer();
    client.connect().await.unwrap();
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-start-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let new = |id: &str, workspace: &str, text: &str| NewAgent {
        draft: id.into(),
        workspace: workspace.into(),
        folder: folder.to_str().unwrap().into(),
        provider: "echo".into(),
        prompt: draft(text),
        ..NewAgent::default()
    };
    let workspace = open_project(&client, &folder).await;
    let start = async |new: NewAgent| {
        let started = tokio::time::timeout(PATIENCE, client.start_agent(new)).await;
        started.expect("an answer")
    };

    // Its prompt shows before the daemon tells of it, and once afterwards.
    let first = start(new("draft_1", &workspace, "one")).await.unwrap();
    let shown = chats.shown();
    let open = shown.get(&first.id).unwrap().open.clone().unwrap();
    assert_eq!(said(&open), [('>', "one".to_owned())]);
    viewer.show([first.id.clone()]);
    tells(&mut chats, &first.id, &["one"]).await;

    // Twice the same is one agent. Anything else is another one.
    let same = start(new("draft_1", &workspace, "one")).await.unwrap();
    assert_eq!(same.id, first.id);
    let other = start(new("draft_1", &workspace, "other")).await.unwrap();
    assert_ne!(other.id, first.id);
    let both = tokio::join!(
        start(new("draft_2", &workspace, "both")),
        start(new("draft_2", &workspace, "both")),
    );
    assert_eq!(both.0.unwrap().id, both.1.unwrap().id);

    let mut agents = 3;
    for breaks in [Breaks::BeforeRequest, Breaks::BeforeAnswer] {
        line.break_once(breaks);
        let id = format!("draft_{breaks:?}");
        let agent = start(new(&id, &workspace, "again")).await.unwrap();
        assert!(line.is_broken(), "{breaks:?}");
        viewer.show([agent.id.clone()]);
        tells(&mut chats, &agent.id, &["again"]).await;
        agents += 1;
        looks(&mut directory, |shown| {
            shown.agents.iter().count() == agents
        })
        .await;
    }

    let mut unknown = new("draft_3", &workspace, "one");
    unknown.provider = "nobody".into();
    let refused = start(unknown).await;
    assert!(
        matches!(refused, Err(Failure::Refused { .. })),
        "{refused:?}"
    );

    // What clients say to daemons before 0.8.
    let old = json!({
        "type": "create_agent_request", "requestId": "", "workspaceId": workspace,
        "config": { "provider": "echo", "cwd": folder },
    });
    let mut old: CreateAgentRequestMessage = serde_json::from_value(old).unwrap();
    let answer = client.ask(old.clone()).await.unwrap();
    assert_eq!(made_at_once(&answer).unwrap().provider, "echo");
    old.config.provider = "nobody".into();
    let answer = client.ask(old).await.unwrap();
    let refused = made_at_once(&answer);
    assert!(
        matches!(refused, Err(Failure::Refused { .. })),
        "{refused:?}"
    );
    agents += 1;
    looks(&mut directory, |shown| {
        shown.agents.iter().count() == agents
    })
    .await;

    drop((client, watcher));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_workspace_is_made_once_with_its_agent() {
    let daemon = Daemon::start(None).await;
    let line = Line::to(&daemon).await;
    let mut settings = daemon.settings("maker", None);
    settings.address = line.address.parse().unwrap();
    let client = Client::start_with(settings);
    let mut directory = client.directory();
    let mut chats = client.chats();
    let viewer = client.viewer();
    client.connect().await.unwrap();
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-make-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "-q", "-b", "main"]);
    git(&folder, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&folder, &["branch", "other"]);
    open_project(&client, &folder).await;
    looks(&mut directory, |shown| {
        shown.workspaces.projects().count() == 1
    })
    .await;
    let project = directory
        .shown()
        .workspaces
        .projects()
        .next()
        .unwrap()
        .project_id
        .clone();
    let path = folder.to_str().unwrap();
    let make = async |new: NewWorkspace| {
        let mut early = None;
        let ready = |workspace: &CreationSnapshotWorkspace| early = Some(workspace.id.clone());
        let made = tokio::time::timeout(PATIENCE, client.create_workspace(new, ready)).await;
        let made: MadeWorkspace = made.expect("an answer").unwrap();
        assert_eq!(early.as_ref(), Some(&made.workspace.id));
        made
    };
    let source =
        |source: Value| -> WorkspaceCreateRequestSource { serde_json::from_value(source).unwrap() };

    let empty = make(NewWorkspace {
        draft: "draft_1".into(),
        source: source(json!({ "kind": "directory", "path": path, "projectId": project })),
        agent: None,
        about: String::new(),
    });
    let empty = empty.await;
    assert_eq!(empty.agent, None);
    assert_eq!(empty.workspace.workspace_directory.as_deref(), Some(path));

    // A new branch in a new worktree, while the connection goes away.
    line.break_once(Breaks::BeforeAnswer);
    let new = |name: &str, action: &str, reference: &str| NewWorkspace {
        draft: name.into(),
        source: source(json!({
            "kind": "worktree", "cwd": path, "projectId": project, "worktreeSlug": name,
            "action": action, "refName": reference,
        })),
        agent: Some(NewAgent {
            draft: name.into(),
            folder: path.into(),
            provider: "echo".into(),
            prompt: draft("one"),
            ..NewAgent::default()
        }),
        about: String::new(),
    };
    let branched = make(new("off", "branch-off", "refs/heads/main")).await;
    assert!(line.is_broken());
    let agent = branched.agent.unwrap();
    let tree = branched.workspace.workspace_directory.unwrap();
    assert_ne!(tree, path);
    assert_eq!(agent.cwd, tree);
    viewer.show([agent.id.clone()]);
    tells(&mut chats, &agent.id, &["one"]).await;
    let again = make(new("off", "branch-off", "refs/heads/main")).await;
    assert_eq!(again.workspace.id, branched.workspace.id);

    // An existing branch, which is held from then on.
    let worked = make(new("on", "checkout", "other")).await;
    let checkout = client.checkout(path);
    let worktrees = checkout.worktrees().await.unwrap();
    let held = worktrees
        .iter()
        .find(|own| own.branch_name.as_deref() == Some("other"));
    assert_eq!(
        held.map(|own| &own.path),
        worked.workspace.workspace_directory.as_ref()
    );
    let own = worktrees.iter().filter(|own| own.contains_cwd);
    assert_eq!(own.map(|own| &*own.path).collect::<Vec<_>>(), [path]);
    let branches = checkout.branch_details("oth").await.unwrap();
    let names: Vec<_> = branches.iter().map(|branch| &*branch.name).collect();
    assert_eq!(names, ["other"]);
    assert_eq!(branches[0].has_local, Some(true));

    looks(&mut directory, |shown| shown.workspaces.iter().count() == 4).await;
    drop(client);
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_session_becomes_an_agent() {
    let daemon = Daemon::start(None).await;
    let client = daemon.client("writer", None);
    let mut directory = client.directory();
    client.connect().await.unwrap();
    let wanted = |text: &str| WantedSessions {
        provider: "importing".into(),
        folder: None,
        text: text.into(),
        limit: 15,
    };
    let listed = client.recent_sessions(&wanted("")).await.unwrap();
    assert_eq!(listed.provider_errors.unwrap_or_default(), []);
    let [session] = &listed.entries[..] else {
        panic!("{:?}", listed.entries);
    };
    assert_eq!(session.title.as_deref(), Some("Sort"));
    assert_eq!(session.last_prompt_preview.as_deref(), Some("Again"));
    let nothing = client.recent_sessions(&wanted("other")).await.unwrap();
    assert_eq!(nothing.entries, []);

    let import = Import {
        provider: session.provider_id.clone(),
        handle: session.provider_handle_id.clone(),
        folder: session.cwd.clone(),
        home: Home::OfFolder,
    };
    let unknown = Import {
        provider: "nobody".into(),
        ..import.clone()
    };
    let refused = client.import_session(&unknown).await;
    assert!(
        matches!(refused, Err(Failure::Refused { .. })),
        "{refused:?}"
    );
    let agent = client.import_session(&import).await.unwrap();
    assert_eq!(
        (&agent.provider, &agent.cwd),
        (&import.provider, &import.folder)
    );
    let workspace = agent.workspace_id.expect("a workspace");
    looks(&mut directory, |shown| {
        shown.agents.get(&agent.id).is_some() && shown.workspaces.get(&workspace).is_some()
    })
    .await;
    let listed = client.recent_sessions(&wanted("")).await.unwrap();
    assert_eq!(listed.entries, []);
    assert_eq!(listed.filtered_already_imported_count, Some(1));

    drop(client);
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn labels_follow_the_daemon() {
    /// Waits until these are all the labels.
    async fn are(labels: &mut WorkspaceLabels, wanted: &[&WorkspaceLabelDefinition]) {
        let done = async {
            while !labels.all().iter().eq(wanted.iter().copied()) {
                labels.changed().await.expect("an open client").unwrap();
            }
        };
        let done = tokio::time::timeout(PATIENCE, done).await;
        done.unwrap_or_else(|_| panic!("{:?}", labels.all()));
    }
    let label = |name: &str, color| WorkspaceLabelDefinition {
        name: name.into(),
        color,
    };

    let mut daemon = Daemon::start(None).await;
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-labels-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let client = daemon.client("reader", None);
    let mut directory = client.directory();
    let mut labels = client.workspace_labels();
    client.connect().await.unwrap();
    let writer = daemon.client("writer", None);
    writer.connect().await.unwrap();
    let workspace = open_project(&writer, &folder).await;
    let has = |shown: &directory::Shown, names: &[&str]| {
        let own = shown.workspaces.get(&workspace);
        own.is_some_and(|own| own.labels.iter().flatten().eq(names))
    };

    // The daemon keeps the first way to write it, and its color.
    let urgent = label("Urgent", WorkspaceLabelColor::Red);
    let again = label("urgent", WorkspaceLabelColor::Sky);
    let later = label("Later", WorkspaceLabelColor::Teal);
    for own in [&urgent, &again, &later] {
        let set = writer.label_workspace(&workspace, own.clone(), true);
        set.await.unwrap();
    }
    are(&mut labels, &[&urgent, &later]).await;
    looks(&mut directory, |shown| has(shown, &["Urgent", "Later"])).await;

    // One that no workspace has any more is still there to choose.
    let taken = writer.label_workspace(&workspace, again, false);
    taken.await.unwrap();
    looks(&mut directory, |shown| has(shown, &["Later"])).await;
    are(&mut labels, &[&urgent, &later]).await;

    let refused = client
        .label_workspace("nowhere", urgent.clone(), true)
        .await;
    assert!(
        matches!(refused, Err(Failure::Refused { .. })),
        "{refused:?}"
    );

    // They stay while the daemon is away, and changes after that come too.
    let lost = client.until(|status| status.state != State::Connected);
    tokio::join!(daemon.order("restart"), lost);
    assert_eq!(labels.all().len(), 2);
    let more = label("More", WorkspaceLabelColor::Blue);
    writer.connect().await.unwrap();
    let set = writer.label_workspace(&workspace, more.clone(), true);
    set.await.unwrap();
    are(&mut labels, &[&urgent, &later, &more]).await;

    // A change is for all workspaces that have the label.
    assert_eq!(writer.count_labelled("later").await.unwrap(), 1);
    assert_eq!(writer.count_labelled("Urgent").await.unwrap(), 0);
    let taken = writer.update_label("Later", Some("Urgent".into()), None);
    let taken = taken.await;
    assert!(matches!(taken, Err(Failure::Refused { .. })), "{taken:?}");
    let soon = label("Soon", WorkspaceLabelColor::Pink);
    let change = writer.update_label("Later", Some("Soon".into()), Some(soon.color));
    change.await.unwrap();
    // With another name it is the last one, as in Paseo's app.
    are(&mut labels, &[&urgent, &more, &soon]).await;
    looks(&mut directory, |shown| has(shown, &["Soon", "More"])).await;
    writer.delete_label("Soon").await.unwrap();
    are(&mut labels, &[&urgent, &more]).await;
    looks(&mut directory, |shown| has(shown, &["More"])).await;

    drop((client, writer, labels));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_fork_knows_the_chat_up_to_a_row() {
    let daemon = Daemon::start(None).await;
    let client = daemon.client("writer", None);
    let mut chats = client.chats();
    let viewer = client.viewer();
    client.connect().await.unwrap();
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-fork-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let new = NewAgent {
        draft: "draft_1".into(),
        workspace: open_project(&client, &folder).await,
        folder: folder.to_str().unwrap().into(),
        provider: "echo".into(),
        prompt: draft("one"),
        ..NewAgent::default()
    };
    let agent = client.start_agent(new).await.unwrap().id;
    viewer.show([agent.clone()]);
    tells(&mut chats, &agent, &["one"]).await;
    let shown = chats.shown();
    let open = shown.get(&agent).unwrap().open.clone().unwrap();
    let rows = open.chat.rows.settled.iter().chain(&open.chat.rows.live);
    let mut replies = rows.filter(|row| matches!(row.content, Content::Reply(_)));
    let reply = replies.next_back().unwrap().position.clone().unwrap();
    prompt(&client, &agent, "two").await;
    tells(&mut chats, &agent, &["one", "two"]).await;

    let up_to = client.fork_context(&agent, Boundary::Row(reply)).await;
    let up_to = up_to.unwrap();
    assert!(up_to.attachment.text.contains("echo: one"), "{up_to:?}");
    assert!(!up_to.attachment.text.contains("two"), "{up_to:?}");
    let all = client.fork_context(&agent, Boundary::Now).await.unwrap();
    assert!(all.attachment.text.contains("echo: two"), "{all:?}");
    assert!(all.count > up_to.count);
    let missing = client.fork_context("nobody", Boundary::Now).await;
    assert!(
        matches!(missing, Err(Failure::Refused { .. })),
        "{missing:?}"
    );

    drop(client);
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn changed_files_are_followed() {
    let mut daemon = Daemon::start(None).await;
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-changes-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "-q", "-b", "main"]);
    std::fs::write(folder.join("a.txt"), "one\n").unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "-q", "-m", "first"]);
    git(&folder, &["checkout", "-q", "-b", "other"]);
    std::fs::write(folder.join("b.txt"), "one\n").unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "-q", "-m", "second"]);
    std::fs::write(folder.join("a.txt"), "two\n").unwrap();

    let client = daemon.client("reader", None);
    client.connect().await.unwrap();
    open_project(&client, &folder).await;
    let wish = |comparison| Wish {
        folder: folder.to_str().unwrap().into(),
        comparison,
        ignores_spaces: false,
        is_active: true,
    };
    let mut changes = client.changes(wish(Comparison::Uncommitted));
    shows_files(&mut changes, &["a.txt"]).await;
    changes.set(wish(Comparison::Base));
    shows_files(&mut changes, &["b.txt"]).await;
    changes.set(wish(Comparison::All));
    shows_files(&mut changes, &["a.txt", "b.txt"]).await;

    // The daemon tells it by itself.
    std::fs::write(folder.join("c.txt"), "new\n").unwrap();
    shows_files(&mut changes, &["a.txt", "b.txt", "c.txt"]).await;

    // What happens while nobody listens comes with the next connection.
    let lost = client.until(|status| status.state != State::Connected);
    tokio::join!(daemon.order("restart"), lost);
    std::fs::remove_file(folder.join("c.txt")).unwrap();
    shows_files(&mut changes, &["a.txt", "b.txt"]).await;

    drop((client, changes));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

#[tokio::test]
#[ignore = "needs the original daemon"]
async fn a_commit_tells_what_it_changed_in_a_file() {
    let daemon = Daemon::start(None).await;
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let folder = folder.join(format!("paseo-client-commit-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "-q", "-b", "main"]);
    git(&folder, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&folder, &["checkout", "-q", "-b", "other"]);
    std::fs::write(folder.join("a.txt"), "one\n").unwrap();
    std::fs::write(folder.join("b.bin"), [0, 1, 2, 0]).unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "-q", "-m", "second"]);

    let client = daemon.client("reader", None);
    client.connect().await.unwrap();
    open_project(&client, &folder).await;
    let checkout = client.checkout(folder.to_str().unwrap());
    let mut commits = checkout.commits();
    knows(&mut commits, |commits| !commits.commits.is_empty()).await;
    let shown = commits.shown().value.unwrap();
    let commit = &shown.commits[0].about;
    let file = checkout.file_in_commit(&commit.sha, "a.txt").await;
    let file = file.unwrap().expect("a text");
    assert_eq!((&*file.path, file.additions), ("a.txt", 1));
    assert_eq!(file.change, paseo_changes::Change::Added);
    let Body::Hunks(hunks) = &file.body else {
        panic!("{file:?}");
    };
    assert!(hunks[0].lines.iter().any(|line| line.text == "one"));

    let about = commit.files.iter().find(|file| file.path == "b.bin");
    let picture = checkout.file_in_commit(&commit.sha, "b.bin").await.unwrap();
    let picture = picture.unwrap_or_else(|| paseo_changes::file_without_text(about.unwrap()));
    assert_eq!(picture.body, Body::Binary);
    let missing = checkout.file_in_commit(&commit.sha, "c.txt").await;
    assert_eq!(missing, Ok(None));
    let unknown = checkout.file_in_commit("0123456789", "a.txt").await;
    assert!(
        matches!(unknown, Err(Failure::Refused { .. })),
        "{unknown:?}"
    );

    drop((client, commits));
    std::fs::remove_dir_all(folder).unwrap();
    daemon.end().await;
}

async fn shows_files(changes: &mut Changes, paths: &[&str]) {
    let shows = |diff: Diff| match diff {
        Diff::Files { files, .. } => files
            .iter()
            .map(|file| &*file.path)
            .eq(paths.iter().copied()),
        _ => false,
    };
    let done = async {
        while !shows(changes.shown()) {
            changes.changed().await.expect("an open client");
        }
    };
    let done = tokio::time::timeout(PATIENCE, done).await;
    done.unwrap_or_else(|_| panic!("{:?}", changes.shown()));
}
