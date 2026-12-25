//! Plays what made-up daemons told Paseo's app, which has to show and open the same.
//!
//! `clients/compare/record-notifications.mjs` made the stories. `PASEO_STORIES` names a file with others.

use std::collections::BTreeMap;

use paseo_notifications::testing::FakeSystem;
use paseo_notifications::{
    Board, Destination, Listed, Notice, NoticeId, Permission, Place, PluginOpens, Sent, Sight,
    TabSign, Teller, waiting,
};
use paseo_protocol::{
    AgentAttentionRequiredMessagePayload, AgentSnapshotPayload, CreationSnapshotWorkspaceStatus,
    PluginNotificationMessagePayload, TerminalAttentionRequiredPayload,
};
use paseo_settings::{Happening, Notifications};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Story {
    on_desktop: bool,
    permission: String,
    steps: Vec<Step>,
    signs: Signs,
}

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    act: Act,
    /// The title, the text and whether the system plays no sound.
    #[serde(default)]
    shown: Vec<(String, Option<String>, bool)>,
    #[serde(default)]
    opened: Vec<Value>,
    /// How often the person was asked up to now.
    asked: usize,
    focused: usize,
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Act {
    Agent {
        host: String,
        payload: Box<AgentAttentionRequiredMessagePayload>,
        /// `None` if the app does not have the focus.
        sight: Option<SeenAgent>,
    },
    Terminal {
        host: String,
        payload: Box<TerminalAttentionRequiredPayload>,
    },
    Plugin {
        host: String,
        payload: Box<PluginNotificationMessagePayload>,
    },
    Wish {
        part: String,
        name: String,
        is_on: bool,
    },
    Try,
    Answer {
        permission: String,
    },
    Click {
        index: u64,
        has_window: bool,
    },
    Ready {
        is_ready: bool,
    },
    Sound {
        play_sound: bool,
    },
}

#[derive(Deserialize)]
struct SeenAgent {
    agent: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Signs {
    hosts: Vec<Host>,
    show_background: bool,
    number: Option<usize>,
    tab: String,
}

#[derive(Deserialize)]
struct Host {
    workspaces: Vec<Workspace>,
    agents: Vec<Agent>,
}

#[derive(Deserialize)]
struct Workspace {
    status: CreationSnapshotWorkspaceStatus,
    background: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Agent {
    status: String,
    background: bool,
    is_archived: bool,
    requires_attention: bool,
    /// Whether it waits for a permission.
    asks: bool,
    workspace: Option<usize>,
}

fn permission(word: &str) -> Permission {
    match word {
        "granted" => Permission::Granted,
        "denied" => Permission::Denied,
        "default" => Permission::Open,
        other => panic!("no permission is {other}"),
    }
}

fn wish(wanted: &mut Notifications, part: &str, name: &str, is_on: bool) {
    match part {
        "" => wanted.are_on = is_on,
        "plugins" => wanted.plugins.are_on = is_on,
        "events" => {
            let named = |what: &Happening| what.as_str() == name;
            wanted.tell(Happening::ALL.into_iter().find(named).unwrap(), is_on);
        }
        "muted" => {
            for id in wanted.plugins.muted().to_vec() {
                wanted.plugins.mute(&id, false);
            }
            wanted.plugins.mute(name, !is_on);
        }
        other => panic!("no part is {other}"),
    }
}

fn written(destination: &Destination) -> Value {
    let plugin = match destination {
        Destination::Agent { host, agent } => {
            return json!({ "kind": "agent", "serverId": host, "agentId": agent });
        }
        Destination::Terminal {
            host,
            workspace,
            terminal,
        } => {
            return json!({
                "kind": "terminal", "serverId": host, "workspaceId": workspace, "terminalId": terminal,
            });
        }
        Destination::Host { host } => return json!({ "kind": "host", "serverId": host }),
        Destination::Plugin(plugin) => plugin,
    };
    let mut own = json!({
        "kind": "plugin", "serverId": plugin.host, "pluginId": plugin.plugin, "notificationId": plugin.notice,
    });
    if let Some(opens) = &plugin.opens {
        own["open"] = match opens {
            PluginOpens::Agent(id) => json!({ "type": "agent", "agentId": id }),
            PluginOpens::Workspace(id) => json!({ "type": "workspace", "workspaceId": id }),
            PluginOpens::Screen { id, params: None } => json!({ "type": "screen", "screenId": id }),
            PluginOpens::Screen { id, params } => {
                json!({ "type": "screen", "screenId": id, "params": params })
            }
        };
    }
    if let Some(data) = &plugin.data {
        own["data"] = data.clone().into();
    }
    own
}

fn teller(tellers: &mut BTreeMap<String, Teller>, host: String) -> &mut Teller {
    let new = Teller::new(&*host);
    tellers.entry(host).or_insert(new)
}

fn play(story: Story) {
    let system = FakeSystem::new(match permission(&story.permission) {
        // Paseo asks Electron only whether it can show any.
        Permission::Denied if story.on_desktop => Permission::Unsupported,
        permission => permission,
    });
    let place = if story.on_desktop {
        Place::Desktop { plays_sound: true }
    } else {
        Place::Browser
    };
    let mut board = Board::new(system, place);
    let mut tellers = BTreeMap::new();
    let mut wanted = Notifications::default();
    let mut seen = 0;
    for step in story.steps {
        let mut opened = Vec::new();
        let notice = match step.act {
            Act::Agent {
                host,
                payload,
                sight,
            } => {
                let sight = sight.as_ref();
                let sight = sight.map_or(Sight::Elsewhere, |own| Sight::App(own.agent.as_deref()));
                teller(&mut tellers, host).agent(&payload, sight, &wanted)
            }
            Act::Terminal { host, payload } => {
                teller(&mut tellers, host).terminal(&payload, &wanted)
            }
            Act::Plugin { host, payload } => teller(&mut tellers, host).plugin(&payload, &wanted),
            Act::Try => Some(Notice::for_trying()),
            Act::Wish { part, name, is_on } => {
                wish(&mut wanted, &part, &name, is_on);
                None
            }
            Act::Answer { permission: said } => {
                let said = permission(&said);
                board.system_mut().permission = said;
                board.answered(said == Permission::Granted);
                None
            }
            Act::Click { index, has_window } => {
                board.system_mut().has_window = has_window;
                opened.extend(board.clicked(NoticeId(index)));
                None
            }
            Act::Ready { is_ready: true } => {
                opened = board.can_open();
                None
            }
            Act::Ready { is_ready: false } => {
                board.cannot_open();
                None
            }
            Act::Sound { play_sound } => {
                board.place = Place::Desktop {
                    plays_sound: play_sound,
                };
                None
            }
        };
        if let Some(notice) = notice {
            let before = board.system().shown.len();
            let sent = board.tell(notice);
            let is_new = board.system().shown.len() > before;
            assert_eq!(sent == Sent::Shown, is_new);
        }
        let system = board.system();
        let shown = system.shown[seen..].iter().map(|(_, shown)| {
            let shown = shown.clone();
            (shown.title, shown.body, shown.is_silent)
        });
        assert_eq!(shown.collect::<Vec<_>>(), step.shown);
        seen = system.shown.len();
        let opened: Vec<_> = opened.iter().map(written).collect();
        assert_eq!(opened, step.opened);
        assert_eq!(
            (system.asked, system.brought_to_front),
            (step.asked, step.focused)
        );
    }
}

fn snapshot(agent: &Agent) -> AgentSnapshotPayload {
    let asks = json!({ "id": "r", "provider": "p", "name": "Bash", "kind": "tool" });
    let mut said = json!({
        "id": "a", "provider": "p", "cwd": "/", "model": null, "title": null, "status": agent.status, "currentModeId": null,
        "createdAt": "2026-12-25T10:00:00.000Z", "updatedAt": "2026-12-25T10:00:00.000Z", "lastUserMessageAt": null,
        "capabilities": {
            "supportsStreaming": true, "supportsSessionPersistence": true, "supportsDynamicModes": true,
            "supportsMcpServers": true, "supportsReasoningStream": true, "supportsToolInvocations": true,
        },
        "availableModes": [], "pendingPermissions": if agent.asks { vec![asks] } else { vec![] }, "persistence": null, "labels": {},
        "background": agent.background, "requiresAttention": agent.requires_attention,
    });
    if agent.is_archived {
        said["archivedAt"] = "2026-12-25T10:00:00.000Z".into();
    }
    serde_json::from_value(said).unwrap()
}

fn compare_signs(signs: &Signs) {
    let workspaces = signs.hosts.iter().flat_map(|host| &host.workspaces);
    let listed = workspaces.map(|workspace| Listed {
        what: workspace.status,
        is_in_background: workspace.background,
    });
    let number = waiting(listed, signs.show_background).map(usize::from);
    assert_eq!(number, signs.number);

    let agents = signs.hosts.iter().flat_map(|host| {
        host.agents.iter().map(|agent| {
            let workspace = agent.workspace.and_then(|index| host.workspaces.get(index));
            let is_in_background = workspace.is_some_and(|workspace| workspace.background);
            (snapshot(agent), is_in_background)
        })
    });
    let agents: Vec<_> = agents.collect();
    let listed = agents.iter().map(|(what, is_in_background)| Listed {
        what,
        is_in_background: *is_in_background,
    });
    let tab = match TabSign::of(listed, signs.show_background) {
        TabSign::Nothing => "none",
        TabSign::Running => "running",
        TabSign::Attention => "attention",
    };
    assert_eq!(tab, signs.tab);
}

#[test]
fn it_shows_and_opens_what_the_original_does() {
    let other = std::env::var("PASEO_STORIES").ok();
    let other = other.map(|file| std::fs::read_to_string(file).unwrap());
    let stories = other
        .as_deref()
        .unwrap_or(include_str!("original-stories.jsonl"));
    for (number, story) in stories.lines().enumerate() {
        println!("story {number}");
        let story: Story = serde_json::from_str(story).unwrap();
        compare_signs(&story.signs);
        play(story);
    }
}
