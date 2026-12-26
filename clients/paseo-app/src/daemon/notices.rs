//! Tells the person what the daemons report, and goes to it after a click.

use std::num::NonZeroUsize;

use gpui::{App, Context, Task, Window};
use paseo_client::connection::State;
use paseo_client::directory::{Progress, Shown};
use paseo_network::Client;
use paseo_notifications::{Destination, Listed, PluginOpens, Sight, Teller, waiting};
use paseo_protocol::SessionOutboundMessage as Message;
use paseo_workspaces::{HostId, WorkspaceKey};

use super::{Daemons, LinkId};
use crate::say;

/// What one daemon told so far.
pub(super) struct Told {
    /// Comes with the first message for a notice.
    teller: Option<Teller>,
    /// How many of its workspaces wait for the person.
    waiting: usize,
    _count: Option<Task<()>>,
}

/// Where a click leads on a daemon.
pub(super) enum Goal {
    Agent(String),
    Terminal { workspace: String, id: String },
    Workspace(String),
    FirstScreen,
}

fn goal(opens: Destination) -> (String, Goal) {
    match opens {
        Destination::Agent { host, agent } => (host, Goal::Agent(agent)),
        Destination::Terminal {
            host,
            workspace,
            terminal: id,
        } => (host, Goal::Terminal { workspace, id }),
        Destination::Host { host } => (host, Goal::FirstScreen),
        // The app has no plugins yet, and without them this is what Paseo does.
        Destination::Plugin(plugin) => {
            let goal = match plugin.opens {
                Some(PluginOpens::Agent(agent)) => Goal::Agent(agent),
                Some(PluginOpens::Workspace(workspace)) => Goal::Workspace(workspace),
                Some(PluginOpens::Screen { .. }) | None => Goal::FirstScreen,
            };
            (plugin.host, goal)
        }
    }
}

pub(super) const fn may_tell(message: &Message) -> bool {
    matches!(
        message,
        Message::AgentAttentionRequired(_)
            | Message::TerminalAttentionRequired(_)
            | Message::PluginNotification(_)
    )
}

/// As the list of workspaces, which leaves out those in the background.
fn count(shown: &Shown) -> usize {
    let workspaces = shown.workspaces.iter().map(|workspace| Listed {
        what: workspace.status,
        is_in_background: workspace.background == Some(true),
    });
    waiting(workspaces, false).map_or(0, Into::into)
}

impl Daemons {
    /// Follows how many workspaces of a daemon wait, if there is an icon to show it on.
    pub(super) fn count_waiting(&self, id: LinkId, client: &Client, cx: &Context<Self>) -> Told {
        let follow = self.notices.as_ref().map(|_| {
            let mut directory = client.directory();
            cx.spawn(async move |daemons, cx| {
                while let Some(shown) = directory.changed().await {
                    let told = daemons.update(cx, |daemons, cx| {
                        if let Some(link) = daemons.links.get_mut(&id) {
                            link.told.waiting = count(&shown);
                        }
                        daemons.show_waiting(cx);
                    });
                    if told.is_err() {
                        break;
                    }
                }
            })
        });
        Told {
            teller: None,
            waiting: 0,
            _count: follow,
        }
    }

    /// Puts the number of all daemons on the app's icon.
    pub(super) fn show_waiting(&self, cx: &mut Context<Self>) {
        let all = self.links.values().map(|link| link.told.waiting).sum();
        if let Some(notices) = &self.notices {
            notices.update(cx, |notices, _| {
                notices.count(NonZeroUsize::new(all));
            });
        }
    }

    fn host_of(&self, id: LinkId, cx: &App) -> Option<HostId> {
        let host = self.hosts.read(cx).at(&self.links.get(&id)?.connection)?;
        Some(HostId(host.server_id().as_str().into()))
    }

    /// Whether this window is connected to the host.
    fn hears(&self, host: &HostId, cx: &App) -> bool {
        self.links.iter().any(|(id, link)| {
            link.client.status().state == State::Connected
                && self.host_of(*id, cx).as_ref() == Some(host)
        })
    }

    /// The agent of this host that the window shows.
    fn seen_agent(&self, host: &HostId, cx: &App) -> Option<String> {
        let (at, agent) = self.screens.upgrade()?.read(cx).seen_agent()?;
        (at == *host).then_some(agent)
    }

    pub(super) fn tell(
        &mut self,
        id: LinkId,
        message: &Message,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(notices), Some(host)) = (self.notices.clone(), self.host_of(id, cx)) else {
            return;
        };
        let own = cx.entity_id();
        let others = self.windows.all();
        // Every window hears it, and the oldest one tells it for all.
        let teller = others
            .iter()
            .find(|(_, one)| one.entity_id() == own || one.read(cx).hears(&host, cx));
        if teller.is_some_and(|(_, one)| one.entity_id() != own) {
            return;
        }
        let seen = if window.is_window_active() {
            Some(self.seen_agent(&host, cx))
        } else {
            let in_front = cx.active_window();
            let front = others
                .iter()
                .find(|(at, one)| Some(*at) == in_front && one.entity_id() != own);
            front.map(|(_, one)| one.read(cx).seen_agent(&host, cx))
        };
        let sight = seen
            .as_ref()
            .map_or(Sight::Elsewhere, |agent| Sight::App(agent.as_deref()));
        let Some(link) = self.links.get_mut(&id) else {
            return;
        };
        let wanted = &self.choices.read(cx).settings().notifications;
        let teller = link.told.teller.get_or_insert_with(|| Teller::new(host.0));
        let notice = match message {
            Message::AgentAttentionRequired(said) => teller.agent(&said.payload, sight, wanted),
            Message::TerminalAttentionRequired(said) => teller.terminal(&said.payload, wanted),
            Message::PluginNotification(said) => teller.plugin(&said.payload, wanted),
            _ => None,
        };
        if let Some(notice) = notice {
            // As in Paseo, nobody hears that there was no permission for it.
            let _ = notices.update(cx, |notices, _| notices.tell(notice));
        }
    }

    /// Opens what was clicked while the app was starting.
    pub(super) fn open_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(notices) = self.notices.clone() else {
            return;
        };
        for opens in notices.update(cx, |notices, _| notices.can_open()) {
            self.open_notified(opens, window, cx);
        }
    }

    /// Goes to what a notice is about.
    pub(crate) fn open_notified(
        &mut self,
        opens: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (host, goal) = goal(opens);
        self.lead(host, goal, window, cx);
    }

    /// Goes to something on a host.
    pub(super) fn lead(
        &mut self,
        host: String,
        goal: Goal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hosts = self.hosts.read(cx);
        let is_it = |link: &super::Link| {
            let at = hosts.at(&link.connection);
            at.is_some_and(|at| at.server_id().as_str() == host)
        };
        let Some(id) = self.links.iter().find(|(_, link)| is_it(link)) else {
            say("The host of a notice or a link is not in the list.");
            return;
        };
        let id = *id.0;
        if self.shown.as_ref().is_none_or(|(shown, _)| *shown != id) {
            self.show(id, window, cx);
        }
        self.opening = None;
        let host = HostId(host);
        let workspace = |id| WorkspaceKey { host, id };
        let screens = self.screens.clone();
        // Without the screens there is no window any more.
        let _ = match goal {
            Goal::Agent(agent) => return self.open_agent(id, agent, window, cx),
            Goal::Terminal { workspace: at, id } => screens.update(cx, |screens, cx| {
                screens.open_notified_terminal(workspace(at), &id, window, cx);
            }),
            Goal::Workspace(at) => screens.update(cx, |screens, cx| {
                screens.open_notified_workspace(workspace(at), window, cx);
            }),
            Goal::FirstScreen => self
                .shell
                .update(cx, |shell, cx| shell.leave_front(window, cx)),
        };
    }

    /// Only the daemon knows in which workspace an agent works, so this may have to wait for it.
    fn open_agent(
        &mut self,
        id: LinkId,
        agent: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = self.links.get(&id) else {
            return;
        };
        let mut directory = link.client.directory();
        let screens = self.screens.clone();
        self.opening = Some(cx.spawn_in(window, async move |_, cx| {
            let mut next = Some(directory.shown());
            while let Some(shown) = next {
                let is_known = screens.update_in(cx, |screens, window, cx| {
                    let is_known = screens.knows_agent(&agent);
                    if is_known {
                        screens.open_notified_agent(&agent, window, cx);
                    }
                    is_known
                });
                let is_told = shown.agents.get(&agent).is_some();
                if !matches!(is_known, Ok(false))
                    || shown.agents_progress == Progress::Ready && !is_told
                {
                    break;
                }
                next = directory.changed().await;
            }
        }));
    }
}

#[cfg(all(test, not(target_os = "ios")))]
mod tests {
    use std::time::{Duration, Instant};

    use futures_util::{SinkExt, StreamExt};
    use gpui::{AppContext as _, TestAppContext};
    use paseo_hosts::{Direct, Endpoint, Reached, ServerId};
    use paseo_notifications::PluginDestination;
    use paseo_system_notifications::Event;
    use serde_json::{Value, from_value, json};
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    use super::*;
    use crate::notices::tests::desk;
    use crate::tests::{open, start};

    fn found(id: &str, port: u16) -> Reached {
        Reached {
            server_id: ServerId::new(id).unwrap(),
            label: None,
            connection: Direct {
                endpoint: Endpoint::read(&format!("127.0.0.1:{port}")).unwrap(),
                use_tls: false,
            },
            password: None,
        }
    }

    fn failed(second: u32) -> Message {
        let payload = json!({
            "agentId": "a", "reason": "error", "shouldNotify": true,
            "timestamp": format!("2026-01-01T00:00:0{second}.000Z"),
            "notification": {
                "title": "Agent failed", "body": "No answer.",
                "data": {
                    "serverId": "one", "workspaceId": "w", "agentId": "a", "reason": "error",
                },
            },
        });
        message("agent_attention_required", payload)
    }

    fn message(kind: &str, payload: Value) -> Message {
        from_value(json!({ "type": kind, "payload": payload })).expect("a message")
    }

    #[test]
    fn what_the_daemons_tell_becomes_notices_and_one_number() {
        // The connections run on it. Nobody listens at these ports.
        let network = tokio::runtime::Runtime::new().unwrap();
        let _guard = network.enter();
        let mut app = TestAppContext::single();
        let mut kept = start(&mut app);
        let (_, tell, seen) = desk(&mut kept, &mut app);
        seen.borrow_mut().is_granted = true;
        let (window, daemons) = open(&kept, &mut app);
        kept.hosts.update(&mut app, |hosts, cx| {
            hosts.change(
                |hosts, now| {
                    hosts.keep(found("one", 1), now);
                    hosts.keep(found("two", 2), now);
                },
                cx,
            );
        });
        app.run_until_parked();
        let mut with = |act: &dyn Fn(&mut Daemons, &mut Window, &mut Context<Daemons>)| {
            app.update_window(window, |_, window, cx| {
                daemons
                    .update(cx, |daemons, cx| act(daemons, window, cx))
                    .unwrap();
            })
            .unwrap();
            app.run_until_parked();
        };

        with(&|daemons, window, cx| {
            let one = *daemons.links.keys().next().unwrap();
            for second in [1, 1, 2] {
                daemons.tell(one, &failed(second), window, cx);
            }
        });
        let shown = seen.borrow().shown.clone();
        let titles = shown.iter().map(|(_, notice)| &*notice.title);
        assert_eq!(titles.collect::<Vec<_>>(), ["Agent failed"; 2]);

        with(&|daemons, _, cx| {
            for link in daemons.links.values_mut() {
                link.told.waiting = 2;
            }
            daemons.show_waiting(cx);
            daemons.choices.update(cx, |choices, cx| {
                choices.change(|settings| settings.notifications.are_on = false, cx);
            });
        });
        assert_eq!(seen.borrow().numbers.last(), Some(&NonZeroUsize::new(4)));
        with(&|daemons, window, cx| {
            let one = *daemons.links.keys().next().unwrap();
            daemons.tell(one, &failed(3), window, cx);
        });
        assert_eq!(seen.borrow().shown.len(), 2, "they are off");

        // The host that goes takes its part of the number with it.
        let gone = ServerId::new("two").unwrap();
        with(&|daemons, window, cx| {
            let gone = paseo_settings_view::HostChange::Remove(gone.clone());
            daemons.change(gone, window, cx);
        });
        assert_eq!(seen.borrow().numbers.last(), Some(&NonZeroUsize::new(2)));

        // No daemon was to see yet, so a click waits for one. Then the agent waits until the daemon
        // tells where it works.
        tell.send(Event::Clicked(shown[0].0)).unwrap();
        with(&|_, _, _| {});
        with(&|daemons, window, cx| {
            assert!(daemons.shown.is_none() && daemons.opening.is_none());
            let one = *daemons.links.keys().next().unwrap();
            daemons.show(one, window, cx);
            assert!(daemons.opening.is_some());
        });
    }

    /// A made-up daemon that says the same to each of two clients, after both are there.
    async fn talk(listener: TcpListener) {
        let mut sockets = Vec::new();
        for _ in 0..2 {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_async(stream).await.unwrap();
            socket.next().await.unwrap().unwrap();
            let info = json!({ "status": "server_info", "serverId": "one", "features": {} });
            sockets.push((socket, info));
        }
        let terminal = json!({
            "terminalId": "t", "workspaceId": "w", "cwd": "/w", "reason": "needs_input",
            "shouldNotify": true, "title": "Terminal needs input", "body": "Go on?",
        });
        for (kind, own) in [
            ("status", None),
            ("terminal_attention_required", Some(terminal)),
        ] {
            for (socket, info) in &mut sockets {
                let payload = own.as_ref().unwrap_or(info);
                let message = json!({ "type": kind, "payload": payload });
                let sent = json!({ "type": "session", "message": message }).to_string();
                socket.send(sent.into()).await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        // Keeps the connections.
        std::future::pending().await
    }

    #[test]
    fn two_windows_tell_it_once() {
        let network = tokio::runtime::Runtime::new().unwrap();
        let _guard = network.enter();
        let listener = network.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        network.spawn(talk(listener));

        let mut app = TestAppContext::single();
        app.executor().allow_parking();
        let mut kept = start(&mut app);
        let (_, _tell, seen) = desk(&mut kept, &mut app);
        seen.borrow_mut().is_granted = true;
        let windows = [(); 2].map(|()| open(&kept, &mut app));
        kept.hosts.update(&mut app, |hosts, cx| {
            hosts.change(|hosts, now| hosts.keep(found("one", port), now), cx);
        });
        let start = Instant::now();
        while seen.borrow().shown.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(20), "nothing came");
            app.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
        // The second one had as much time as the first.
        std::thread::sleep(Duration::from_millis(300));
        app.run_until_parked();
        assert_eq!(seen.borrow().shown.len(), 1);
        for (_, daemons) in windows {
            let hears = daemons.read_with(&app, |one, cx| one.hears(&HostId("one".into()), cx));
            assert!(hears.unwrap(), "both windows are connected");
        }
    }

    #[test]
    fn a_plugin_that_is_not_there_leads_to_what_it_named() {
        let to = |opens| {
            let plugin = PluginDestination {
                host: "one".into(),
                plugin: "p".into(),
                notice: "n".into(),
                opens,
                data: None,
            };
            goal(Destination::Plugin(Box::new(plugin))).1
        };
        assert!(matches!(to(Some(PluginOpens::Agent("a".into()))), Goal::Agent(id) if id == "a"));
        assert!(
            matches!(to(Some(PluginOpens::Workspace("w".into()))), Goal::Workspace(id) if id == "w")
        );
        assert!(matches!(to(None), Goal::FirstScreen));
    }
}
