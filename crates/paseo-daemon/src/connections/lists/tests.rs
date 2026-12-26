use std::sync::{Arc, Weak};

use paseo_core::agents::{Plan, Reason, Visibility};
use paseo_core::workspaces::{Wishes, Workspace};
use paseo_protocol::SessionInboundMessage as Request;
use serde_json::{Map, Value, json};

use super::*;
use crate::adapters::agent_hooks::AgentHooks;
use crate::adapters::files::TestFolder;
use crate::adapters::identity::PublicKey;
use crate::adapters::mock::Mock;
use crate::adapters::phones::PushService;
use crate::adapters::skills::SkillFolders;
use crate::adapters::storage::Storage;
use crate::agents::{Agents, When};
use crate::catalogs::{Catalogs, Known, Providers};
use crate::code_hosts::CodeHosts;
use crate::config::{HostNames, Password, Proxies, RelayPlace};
use crate::connections::outbox::{Inbox, Outgoing};
use crate::connections::provider_requests::{self, Form, Old};
use crate::connections::sessions::Session;
use crate::connections::workspace_requests::remove_project;
use crate::connections::{
    Creations, Pairing, Screens, ServerIdentity, Sessions, WebApp, agent_requests, requests,
};
use crate::icons::Icons;
use crate::installations::Installations;
use crate::lifecycle::Stopping;
use crate::passwords::Passwords;
use crate::providers::Provider;
use crate::pushes::Pushes;
use crate::schedules::Schedules;
use crate::scripts::Scripts;
use crate::skills::Skills;
use crate::terminal_worker::launch_inside;
use crate::terminals::{self, Terminals};
use crate::updates::{Notice, Updates};
use crate::watches::Watches;
use crate::workspaces::Directory;

/// Keeps the test provider busy.
const HOLD: &str = "hold a running shell tool call for 60000ms";

pub async fn daemon(folder: &TestFolder) -> Daemon {
    let updates = Arc::new(Updates::default());
    let mock: Arc<dyn Provider> = Arc::new(Mock::default());
    let storage = Storage::open(&folder.0).unwrap();
    let agents = Agents::load(
        Arc::new(Catalogs::new(
            Known::new(Providers::from([("mock".to_owned(), mock)])),
            "/".into(),
            Arc::clone(&updates),
        )),
        storage,
        Arc::clone(&updates),
    );
    let home = folder.0.clone();
    let workspaces = Directory::load(&folder.0, "s".into(), home, Arc::clone(&updates));
    let agents = Arc::new(agents.await.unwrap());
    let home = folder.0.clone();
    let launch = launch_inside(&home);
    let start = terminals::start(None);
    let terminals = Terminals::load(home, launch, start, None, Arc::clone(&updates));
    let terminals = terminals.await;
    let code_hosts = Arc::new(CodeHosts::default());
    let sources = Arc::<CodeHosts>::clone(&code_hosts);
    let audience = Arc::new(Arc::downgrade(&agents));
    let schedules = Schedules::load(&folder.0, Arc::<Weak<Agents>>::clone(&audience));
    let schedules = schedules.await.unwrap();
    let watches = Watches::start(&folder.0, sources, audience).await;
    Daemon {
        home: folder.0.clone(),
        followers: agents.tell_followers("s".into()).await.unwrap(),
        identity: ServerIdentity {
            server_id: "s".into(),
            host_name: "h".into(),
            machine_kind: None,
            desktop: false,
            started_at: String::new(),
        },
        passwords: Passwords::new(Password::None).unwrap(),
        agent_keys: Arc::default(),
        origins: Vec::new(),
        host_names: HostNames::All,
        settings: Arc::default(),
        providers: Box::new(|_| Ok(Known::new(Providers::new()))),
        workspaces: workspaces.unwrap(),
        agents,
        icons: Icons::new(&folder.0),
        installations: Arc::new(Installations::new(Arc::clone(&updates))),
        code_hosts,
        schedules,
        watches,
        creations: Creations::new(folder.0.join("creations"), Arc::default()),
        diffs: Arc::default(),
        lists: Lists::default(),
        terminals,
        agent_hooks: AgentHooks::new(&folder.0, |_| None),
        skills: Skills::new(SkillFolders::new(&folder.0)),
        scripts: Scripts::new(Arc::clone(&updates)),
        updates,
        screens: Screens::default(),
        // Nobody listens there.
        pushes: Pushes::load(
            &folder.0,
            PushService::new(Some("http://127.0.0.1:9")).unwrap(),
        ),
        downloads: crate::connections::Downloads::default(),
        lanes: crate::connections::Lanes::default(),
        sessions: Sessions::new(Arc::default()),
        listen: String::new(),
        stopping: Stopping::new(),
        pairing: Pairing {
            public_key: PublicKey("key".into()),
            relay: RelayPlace {
                endpoint: "relay.example:443".into(),
                use_tls: true,
            },
        },
        relay: crate::connections::Relay::new(
            crate::config::RelaySettings::read(&Value::Null, |_| None).unwrap(),
            paseo_relay::DaemonKeys::read(&format!("{}=", "A".repeat(43))).unwrap(),
        ),
        web_app: WebApp {
            folder: None,
            proxies: Proxies::All,
        },
    }
}

struct Client {
    outbox: Outbox,
    inbox: Inbox,
}

impl Client {
    fn new(daemon: &Daemon) -> Self {
        let (outbox, inbox) = Outbox::new(&daemon.updates, Session::of("c"), Form::default());
        Self { outbox, inbox }
    }

    /// Sends a request and takes everything up to its answer.
    async fn ask(&mut self, daemon: &Daemon, request: Value) -> Value {
        let request = serde_json::from_value(request).unwrap();
        let left = requests::subscribe(request, "", &self.outbox).await;
        assert!(left.is_none());
        loop {
            match self.inbox.queue.recv().await.unwrap() {
                Outgoing::Update(update) => {
                    self.outbox.messages(&update, daemon).await;
                }
                Outgoing::List(list, _) => {
                    let answered = answer(daemon, *list, &self.outbox).await.unwrap().unwrap();
                    let answered = serde_json::to_value(answered).unwrap();
                    return answered["payload"].clone();
                }
                Outgoing::Text(_)
                | Outgoing::Page(_)
                | Outgoing::Frame(_)
                | Outgoing::Bytes(..) => {
                    panic!("not a list")
                }
            }
        }
    }

    /// The messages about what changed since.
    async fn hear(&mut self, daemon: &Daemon) -> Vec<Value> {
        let mut heard = vec![];
        while let Ok(Outgoing::Update(update)) = self.inbox.queue.try_recv() {
            for frame in self.outbox.messages(&update, daemon).await {
                heard.push(serde_json::to_value(frame).unwrap()["message"].clone());
            }
        }
        heard
    }
}

async fn agent(daemon: &Daemon, folder: &TestFolder, id: &str) {
    let cwd = folder.0.to_string_lossy().into_owned();
    let workspace = daemon.workspaces.open(&cwd).await.unwrap().workspace;
    agent_in(daemon, cwd, workspace, id).await;
}

async fn agent_in(daemon: &Daemon, cwd: String, workspace: Workspace, id: &str) {
    let plan = Plan {
        id: id.into(),
        provider: "mock".into(),
        cwd,
        workspace_id: Some(workspace.workspace_id),
        ..Plan::default()
    };
    daemon.agents.create(plan).await.unwrap();
    daemon.agents.announce(id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_comes_back_gets_only_the_agents_that_changed() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    agent(&daemon, &folder, "a").await;
    agent(&daemon, &folder, "b").await;
    let mut client = Client::new(&daemon);
    let ask = |sync: Value| {
        json!({ "type": "fetch_agents_request", "requestId": "r", "scope": "active",
            "subscribe": {}, "sync": sync })
    };
    let first = client.ask(&daemon, ask(json!({}))).await;
    assert_eq!(first["sync"]["mode"], "snapshot");
    assert_eq!(first["entries"].as_array().unwrap().len(), 2);

    daemon
        .agents
        .send("a", HOLD, None, When::Now)
        .await
        .unwrap();
    let heard = client.hear(&daemon).await;
    let last = &heard.last().unwrap()["payload"];
    assert_eq!(last["generation"], first["sync"]["generation"]);
    assert!(last["seq"].as_i64() > first["sync"]["headSeq"].as_i64());

    let place = json!({ "generation": first["sync"]["generation"],
        "afterSeq": first["sync"]["headSeq"] });
    let next = Client::new(&daemon).ask(&daemon, ask(place)).await;
    assert_eq!(next["sync"]["mode"], "changes");
    let changed = next["entries"].as_array().unwrap();
    assert_eq!(
        (changed.len(), &changed[0]["agent"]["id"]),
        (1, &json!("a"))
    );

    let old = json!({ "generation": "before the restart", "afterSeq": 1 });
    let again = client.ask(&daemon, ask(old)).await;
    assert_eq!(again["sync"]["reason"], "generation_changed");
    assert_eq!(again["entries"].as_array().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_renamed_agent_is_no_news_about_its_workspace() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    agent(&daemon, &folder, "a").await;
    for sync in [json!({}), json!(null)] {
        let mut client = Client::new(&daemon);
        let mut ask = json!({ "type": "fetch_workspaces_request", "requestId": "r",
            "subscribe": {}, "sync": sync });
        if sync.is_null() {
            ask.as_object_mut().unwrap().remove("sync");
        }
        let before = client.ask(&daemon, ask.clone()).await;
        let name = format!("after {}", before["entries"][0]["id"]);
        let labels = Map::new();
        let described = daemon.agents.describe("a", Some(&name), &labels);
        described.await.unwrap();
        assert_eq!(client.hear(&daemon).await, Vec::<Value>::new());

        let since = |list: &Value| list["entries"][0]["statusEnteredAt"].clone();
        let after = client.ask(&daemon, ask).await;
        assert!(since(&before).is_string());
        assert_eq!(since(&after), since(&before));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_in_background_workspaces_only_show_when_asked_for() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    let cwd = folder.0.to_string_lossy().into_owned();
    let wishes = Wishes {
        background: Some(true),
        ..Wishes::default()
    };
    let workspace = daemon.workspaces.create(&cwd, wishes).await.unwrap();
    for (sync, all) in [(true, false), (true, true), (false, false), (false, true)] {
        let id = format!("agent-{sync}-{all}");
        let mut client = Client::new(&daemon);
        let mut ask = json!({ "type": "fetch_agents_request", "requestId": "r",
            "scope": "active", "subscribe": {}, "includeBackground": all });
        if sync {
            ask["sync"] = json!({});
        }
        client.ask(&daemon, ask.clone()).await;
        agent_in(&daemon, cwd.clone(), workspace.workspace.clone(), &id).await;
        let told = client.hear(&daemon).await;
        let told = told.iter().any(|message| message["type"] == "agent_update");
        assert_eq!(told, all, "sync {sync}");
        let listed = client.ask(&daemon, ask).await;
        assert_eq!(!listed["entries"].as_array().unwrap().is_empty(), all);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_background_agent_shows_only_to_clients_that_know_it_and_ask() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    let entry = daemon.workspaces.open(&folder.0.to_string_lossy()).await;
    let workspace = entry.unwrap().workspace;
    let asks = [
        (true, true, true),
        (true, true, false),
        (true, false, true),
        (false, true, true),
        (false, true, false),
        (false, false, true),
    ];
    for (sync, known, asked) in asks {
        let all = known && asked;
        let mut client = Client::new(&daemon);
        client.outbox.form.background = known;
        let mut ask = json!({ "type": "fetch_agents_request", "requestId": "r",
            "scope": "active", "subscribe": {}, "includeBackground": asked });
        if sync {
            ask["sync"] = json!({});
        }
        client.ask(&daemon, ask.clone()).await;
        let id = format!("agent-{sync}-{known}-{asked}");
        let plan = Plan {
            id: id.clone(),
            provider: "mock".into(),
            cwd: workspace.cwd.clone(),
            workspace_id: Some(workspace.workspace_id.clone()),
            visibility: Visibility::Background,
            ..Plan::default()
        };
        daemon.agents.create(plan).await.unwrap();
        daemon.agents.announce(&id).await.unwrap();
        let told = client.hear(&daemon).await;
        let told = told.iter().any(|message| message["type"] == "agent_update");
        assert_eq!(told, all, "{id}");
        let listed = client.ask(&daemon, ask).await;
        let listed = listed["entries"].as_array().unwrap();
        assert_eq!(!listed.is_empty(), all, "{id}");
        assert!(listed.iter().all(|one| one["agent"]["background"] == true));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_list_is_not_followed() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    let client = Client::new(&daemon);
    let ask = json!({ "type": "fetch_agents_request", "requestId": "r",
        "subscribe": {}, "sync": {} });
    let Request::FetchAgentsRequest(ask) = serde_json::from_value(ask).unwrap() else {
        panic!("another request")
    };
    let refused = answer(&daemon, List::Agents(ask), &client.outbox).await;
    assert!(matches!(refused, Err(ListError::Invalid(_))));
    agent(&daemon, &folder, "a").await;
    let agent = daemon.agents.get("a").await.unwrap();
    let update = crate::updates::Update::Agent(Box::new(agent));
    assert!(client.outbox.messages(&update, &daemon).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_sees_messages_wait_and_leave() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    agent(&daemon, &folder, "a").await;
    daemon
        .agents
        .send("a", HOLD, None, When::Now)
        .await
        .unwrap();
    let mut client = Client::new(&daemon);
    let ask = json!({ "type": "agent.queue.sync.request", "requestId": "r",
        "args": { "agentId": "a" }, "subscribe": {} });
    let empty = client.ask(&daemon, ask).await;
    assert_eq!(empty["snapshot"]["items"], json!([]));

    daemon
        .agents
        .send("a", HOLD, Some("m"), When::Next)
        .await
        .unwrap();
    let heard = client.hear(&daemon).await;
    let news = &heard.last().unwrap()["payload"];
    assert_eq!(news["prevSeq"], empty["sync"]["headSeq"]);
    assert_eq!(news["event"]["upserts"][0]["value"]["id"], "m");

    daemon.agents.cancel("a").await.unwrap();
    let heard = client.hear(&daemon).await;
    let events = heard.iter().map(|message| &message["payload"]["event"]);
    let held = events.clone().any(|event| event["meta"]["held"] == true);
    assert!(held, "{heard:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_learns_which_conversations_went_on_without_it() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    agent(&daemon, &folder, "a").await;
    agent(&daemon, &folder, "b").await;
    daemon
        .agents
        .send("b", HOLD, None, When::Now)
        .await
        .unwrap();
    let mut cursors = json!({});
    for id in ["a", "b"] {
        let epoch = daemon
            .agents
            .look(id, |_, history| Ok(history.epoch.clone()));
        cursors[id] = json!({ "epoch": epoch.await.unwrap(), "seq": 0 });
    }
    let ask = json!({ "type": "agent.timeline.set_subscription.request", "requestId": "r",
        "agentIds": ["b", "a"], "cursors": cursors });
    let answer = Client::new(&daemon).ask(&daemon, ask.clone()).await;
    assert_eq!(
        answer["timelines"],
        json!({ "a": "current", "b": "behind" })
    );
    assert!(answer["agents"].get("a").is_some() && answer["agents"].get("b").is_none());

    daemon.agents.close().await;
    let answer = Client::new(&daemon).ask(&daemon, ask).await;
    assert_eq!(answer["timelines"]["a"], "behind");
    assert_eq!(answer["agents"], json!({}));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_client_hears_when_an_agent_in_its_list_needs_the_user() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    agent(&daemon, &folder, "a").await;
    let notice = Notice {
        agent: "a".into(),
        workspace: "w".into(),
        reason: Reason::Finished,
        text: "done".into(),
        at: "t".into(),
        unread_since: None,
        told: Default::default(),
    };
    let update = crate::updates::Update::Notice(Box::new(notice));
    for asks_for_conversations in [true, false] {
        let mut client = Client::new(&daemon);
        client.outbox.form.old = Some(Old {
            asks_for_conversations,
            asks_for_events: true,
            ..Old::default()
        });
        assert!(client.outbox.messages(&update, &daemon).await.is_empty());

        let list = json!({ "type": "fetch_agents_request", "requestId": "r", "subscribe": {} });
        client.ask(&daemon, list).await;
        let heard = client.outbox.messages(&update, &daemon).await;
        let heard = serde_json::to_value(&heard).unwrap()[0]["message"].clone();
        let payload = &heard["payload"];
        assert_eq!(payload["agentId"], "a");
        let notice = match asks_for_conversations {
            true => {
                assert_eq!(heard["type"], "agent_attention_required");
                payload
            }
            false => {
                assert_eq!(heard["type"], "agent_stream");
                assert_eq!(payload["event"]["type"], "attention_required");
                &payload["event"]
            }
        };
        assert_eq!(notice["reason"], "finished");
        assert_eq!(notice["notification"]["body"], "done");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_goes_with_its_workspaces_after_a_warning() {
    let folder = TestFolder::new();
    let daemon = Arc::new(daemon(&folder).await);
    agent(&daemon, &folder, "a").await;
    let entry = daemon.agents.get("a").await.unwrap();
    let workspace = entry.workspace_id.unwrap();
    let project = daemon.workspaces.projects().await.remove(0).project_id;
    daemon
        .agents
        .send("a", HOLD, None, When::Now)
        .await
        .unwrap();
    let mut client = Client::new(&daemon);
    client.outbox.form.warnings = true;
    let list = json!({ "type": "fetch_workspaces_request", "requestId": "r",
        "subscribe": {}, "sync": {} });
    client.ask(&daemon, list.clone()).await;
    let events = vec![paseo_protocol::SessionEventSubscription::ProjectUpdate];
    client.outbox.follow_events("events".into(), events, false);

    let ask = |force: bool| {
        serde_json::from_value(json!({ "type": "project.remove.request", "requestId": "r",
            "projectId": project, "force": force }))
        .unwrap()
    };
    let blocked = remove_project(&daemon, ask(false), &client.outbox).await;
    let blocked = serde_json::to_value(blocked).unwrap()["payload"].clone();
    let warning = "1 agent is still running and will be stopped.";
    assert_eq!(
        (&blocked["accepted"], &blocked["error"]),
        (&json!(false), &json!(warning))
    );
    assert_eq!(blocked["blocked"][0]["warnings"][0]["params"]["count"], 1);
    assert_eq!(daemon.workspaces.projects().await.len(), 1);

    let removed = remove_project(&daemon, ask(true), &client.outbox).await;
    let removed = serde_json::to_value(removed).unwrap()["payload"].clone();
    assert_eq!(removed["accepted"], true, "{removed}");
    assert_eq!(removed["removedWorkspaceIds"], json!([workspace]));
    assert!(daemon.workspaces.projects().await.is_empty());
    let archived = daemon.agents.get("a").await.unwrap();
    assert!(archived.archived_at.is_some() && !archived.works());

    let heard = client.hear(&daemon).await;
    let last = |kind: &str| {
        let mut messages = heard.iter().rev();
        let message = messages.find(|message| message["type"] == kind);
        message.unwrap()["payload"].clone()
    };
    assert_eq!(last("workspace_update")["removedProjectId"], project);
    assert_eq!(last("workspace_update")["id"], workspace);
    assert_eq!(last("project.update")["kind"], "remove");
    assert_eq!(client.ask(&daemon, list).await["entries"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_hears_once_that_an_agent_it_has_is_gone() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    for id in ["a", "b"] {
        agent(&daemon, &folder, id).await;
    }
    let mut client = Client::new(&daemon);
    let list = |mut extra: Value| {
        extra["type"] = "fetch_agents_request".into();
        extra["requestId"] = "1".into();
        extra["subscribe"] = json!({});
        extra
    };
    let id = |found: &Value| found["subscriptionId"].as_str().unwrap().to_owned();
    let plain = id(&client.ask(&daemon, list(json!({}))).await);
    let archived_too = json!({ "filter": { "includeArchived": true } });
    let all = id(&client.ask(&daemon, list(archived_too)).await);
    let page = json!({ "page": { "limit": 1 } });
    let part = id(&client.ask(&daemon, list(page)).await);
    let in_order = json!({ "scope": "active", "sync": {} });
    let found = client.ask(&daemon, list(in_order)).await;
    let numbered = id(&found);
    let head = found["sync"]["headSeq"].as_i64().unwrap();
    let named = json!({ "filter": { "labels": { "area": "docs" } } });
    assert_eq!(client.ask(&daemon, list(named)).await["entries"], json!([]));

    daemon.agents.archive("a").await.unwrap();
    daemon.agents.announce("a").await.unwrap();
    daemon.agents.delete("b").await.unwrap();
    let mut gone: HashMap<String, Vec<String>> = HashMap::new();
    let mut last = head;
    for message in client.hear(&daemon).await {
        let news = &message["payload"];
        if news["kind"] != "remove" {
            continue;
        }
        let subscription = news["subscriptionId"].as_str().unwrap().to_owned();
        let agent = news["agentId"].as_str().unwrap().to_owned();
        if subscription == numbered {
            last += 1;
            assert_eq!(news["seq"], last);
        }
        gone.entry(subscription).or_default().push(agent);
    }
    let part = gone.remove(&part).unwrap();
    assert!(part.contains(&"a".into()) && part.contains(&"b".into()));
    let want = [
        (all, vec!["b"]),
        (numbered, vec!["a", "b"]),
        (plain, vec!["a", "b"]),
    ];
    let want = want.map(|(name, ids)| {
        let ids = ids.into_iter().map(str::to_owned).collect();
        (name, ids)
    });
    assert_eq!(gone, HashMap::from(want));

    let archived = json!({ "filter": { "archivedOnly": true } });
    let found = client.ask(&daemon, list(archived)).await;
    assert_eq!(found["entries"][0]["agent"]["id"], "a");
    assert_eq!(found["entries"].as_array().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_history_has_archived_agents_and_can_be_searched_page_by_page() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    for (id, title) in [
        ("a", "Fix the parser"),
        ("b", "Parser speed"),
        ("c", "Docs"),
    ] {
        agent(&daemon, &folder, id).await;
        let nothing = serde_json::Map::new();
        let named = daemon.agents.describe(id, Some(title), &nothing);
        named.await.unwrap();
    }
    daemon.agents.archive("a").await.unwrap();
    let ask = async |mut request: Value| {
        request["type"] = "fetch_agent_history_request".into();
        request["requestId"] = "1".into();
        request["sort"] = json!([{ "key": "title", "direction": "asc" }]);
        let request = serde_json::from_value(request).unwrap();
        let answer = agent_requests::history(&daemon, request, Form::default())
            .await
            .unwrap();
        let answer = serde_json::to_value(answer).unwrap()["payload"].take();
        let entries = answer["entries"].as_array().unwrap().iter();
        let ids: Vec<_> = entries.map(|one| one["agent"]["id"].to_string()).collect();
        (ids.join(" "), answer["pageInfo"].clone())
    };
    let (all, page) = ask(json!({})).await;
    assert_eq!(all, r#""c" "a" "b""#);
    assert_eq!(page.get("totalCount"), None);
    let current = json!({ "filter": { "includeArchived": false } });
    assert_eq!(ask(current).await.0, r#""c" "b""#);

    let (first, page) = ask(json!({ "search": "prase", "page": { "limit": 1 } })).await;
    assert_eq!((&*first, &page["hasMore"]), (r#""a""#, &json!(true)));
    let next = json!({ "limit": 1, "cursor": page["nextCursor"] });
    let (second, last) = ask(json!({ "search": "prase", "page": next })).await;
    assert_eq!((&*second, &last["hasMore"]), (r#""b""#, &json!(false)));
    assert_eq!(last["prevCursor"], page["nextCursor"]);

    // The name of the folder finds everything, unless only that folder is searched.
    let place = daemon.agents.get("a").await.unwrap().workspace_id;
    let name = folder.0.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(ask(json!({ "search": name })).await.0, all);
    let within = json!({ "search": name, "filter": { "workspaceId": place } });
    assert_eq!(ask(within).await.0, "");
}

#[tokio::test]
async fn clients_hear_when_the_list_of_providers_changes() {
    let folder = TestFolder::new();
    let daemon = daemon(&folder).await;
    let mut client = Client::new(&daemon);
    let ask = |cwd: Option<&str>| {
        let mut ask = json!({ "requestId": "r" });
        ask["type"] = "get_providers_snapshot_request".into();
        if let Some(cwd) = cwd {
            ask["cwd"] = cwd.into();
        }
        serde_json::from_value(ask).unwrap()
    };
    let form = client.outbox.form;
    let folders = [None, Some("/")];
    for folder in folders {
        provider_requests::list(&daemon, ask(folder), form);
        let folder = folder.map(str::to_owned);
        daemon.agents.catalogs().all(&folder).await;
    }
    while client.inbox.queue.try_recv().is_ok() {}
    // Nothing changed.
    provider_requests::list(&daemon, ask(None), form);
    assert!(client.inbox.queue.try_recv().is_err());

    let none = || Ok::<_, ()>(Known::new(Providers::new()));
    daemon.agents.replace_providers(none).await.unwrap();
    let mut folders = vec![];
    while let Ok(Outgoing::Update(update)) = client.inbox.queue.try_recv() {
        // This client did not ask to hear of it.
        client.outbox.form.old = None;
        assert!(client.outbox.messages(&update, &daemon).await.is_empty());
        // An old one hears without asking.
        client.outbox.form.old = Some(Old::default());
        let messages = client.outbox.messages(&update, &daemon).await;
        assert_eq!(messages.len(), 1);
        let message = serde_json::to_value(&messages[0]).unwrap()["message"].take();
        assert_eq!(message["type"], "providers_snapshot_update");
        assert_eq!(message["payload"]["entries"], json!([]));
        folders.push(message["payload"]["cwd"].as_str().map(str::to_owned));
    }
    folders.sort();
    assert_eq!(folders, [None, Some("/".into())]);
}
