//! The usage of accounts, in the sidebar, in its dialog and in the settings.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Task, WeakEntity, Window};
use paseo_client::daemon_config::unchanged;
use paseo_client::hello::ServerInfo;
use paseo_network::{Client, tells_of_usage};
use paseo_protocol::{MutableDaemonConfigPatch, MutableDaemonConfigPatchUsage};
use paseo_screens::Reach;
use paseo_settings_view::{Choices, SettingsScreen};
use paseo_ui::icon::Icon;
use paseo_ui::shell::{Asked, Shell};
use paseo_ui::storage::Storage;
use paseo_usage::hosts::Host;
use paseo_usage::list::Wanted;
use paseo_usage::{Preferences, Report};
use paseo_usage_view::{
    Hosts, KnownHost, Lines, Setting, Told, Usage, UsageDialog, UsageEvent, UsagePage, UsageRow,
    UsageRowEvent, names,
};
use serde_json::{Value, json};

use crate::daemon::{Connected, Daemons, why};

const LINES: &str = "usage-summary-lines";

/// How many lines the summary in the sidebar had last, kept as Paseo's app does it.
fn lines(storage: &dyn Storage) -> Lines {
    let kept = storage.read(LINES).unwrap_or_default();
    let kept: Value = serde_json::from_str(&kept).unwrap_or_default();
    if kept["state"]["lines"] == json!(2) {
        Lines::Two
    } else {
        Lines::One
    }
}

fn keep_lines(storage: &dyn Storage, lines: Lines) {
    let lines = match lines {
        Lines::One => 1,
        Lines::Two => 2,
    };
    let kept = json!({ "state": { "lines": lines }, "version": 0 });
    storage.write(LINES, &kept.to_string());
}

/// Reaches the hosts over the connections of the app.
struct Ways(WeakEntity<Daemons>);

impl Ways {
    fn client(&self, host: &str, cx: &App) -> Option<Client> {
        let daemons = self.0.upgrade()?;
        let mut hosts = daemons.read(cx).connected(cx).into_iter();
        let own = hosts.find(|own| own.host.0 == host)?;
        Some(own.client.clone())
    }
}

/// The host was forgotten just now.
fn gone<T>() -> Task<Result<T, String>> {
    Task::ready(Err("The host is gone".into()))
}

impl Hosts for Ways {
    fn list(
        &self,
        host: &str,
        wanted: Wanted,
        mut told: Told,
        cx: &mut App,
    ) -> Task<Result<Vec<Report>, String>> {
        let Some(client) = self.client(host, cx) else {
            return gone();
        };
        cx.spawn(async move |cx| {
            let told = |report| cx.update(|cx| told(report, cx));
            client.list_usage(wanted, told).await.map_err(why)
        })
    }

    fn turn(&self, host: &str, is_on: bool, cx: &mut App) -> Task<Result<(), String>> {
        let Some(client) = self.client(host, cx) else {
            return gone();
        };
        cx.spawn(async move |_| {
            let change = move |_: &_| {
                Some(MutableDaemonConfigPatch {
                    usage: Some(MutableDaemonConfigPatchUsage { enabled: is_on }),
                    ..unchanged()
                })
            };
            let changed = client.change_daemon_config(change).await;
            changed.map(|_| ()).map_err(why)
        })
    }
}

/// What the usage has to know of a host.
fn known(own: &Connected) -> KnownHost {
    let told = own.told();
    let server = own.client.status().server;
    let can = |feature: &str| server.as_ref().is_some_and(|server| server.can(feature));
    let is_first = matches!(told.reach, Reach::Connecting);
    let config = own.client.daemon_config().shown().config;
    KnownHost {
        host: Host {
            id: own.host.0.clone(),
            label: told.machine.label,
            is_connected: told.is_connected,
            is_connecting: is_first || (told.is_connected && server.is_none()),
            reports: server.as_deref().is_some_and(tells),
        },
        machine: told.machine.icon.unwrap_or(Icon::Server),
        setting: Setting {
            is_supported: can("usageSetting"),
            is_on: config.map(|config| config.usage.as_ref().is_none_or(|usage| usage.enabled)),
        },
    }
}

fn tells(server: &ServerInfo) -> bool {
    tells_of_usage(server)
}

/// Hears what a host tells of its usage by itself.
struct Heard {
    client: Client,
    _config: Task<()>,
    news: Option<Task<()>>,
}

/// Tells [`Usage`] what the app knows of the hosts.
struct Follower {
    shell: WeakEntity<Shell>,
    daemons: WeakEntity<Daemons>,
    usage: Entity<Usage>,
    row: Entity<UsageRow>,
    choices: Entity<Choices>,
    storage: Rc<dyn Storage>,
    heard: BTreeMap<String, Heard>,
}

impl Follower {
    fn follow_hosts(&mut self, cx: &mut Context<Self>) {
        let Some(daemons) = self.daemons.upgrade() else {
            return;
        };
        let all = daemons.read(cx).connected(cx);
        self.heard
            .retain(|id, _| all.iter().any(|own| own.host.0 == *id));
        let hosts: Vec<_> = all.iter().map(|own| self.follow_host(own, cx)).collect();
        self.usage
            .update(cx, |usage, cx| usage.set_hosts(hosts, cx));
        self.follow_active(cx);
    }

    fn follow_host(&mut self, own: &Connected, cx: &mut Context<Self>) -> KnownHost {
        let known = known(own);
        let id = known.host.id.clone();
        let is_same = |heard: &Heard| heard.client.is_same(&own.client);
        if !self.heard.get(&id).is_some_and(is_same) {
            let mut config = own.client.daemon_config();
            let changes = cx.spawn(async move |this, cx| {
                while config.changed().await.is_some() {
                    if this.update(cx, |this, cx| this.follow_hosts(cx)).is_err() {
                        break;
                    }
                }
            });
            let heard = Heard {
                client: own.client.clone(),
                _config: changes,
                news: None,
            };
            self.heard.insert(id.clone(), heard);
        }
        let server = own.client.status().server;
        let tells = server.is_some_and(|server| server.can("usageReportUpdates"));
        let is_on = !known.setting.is_supported || known.setting.is_on == Some(true);
        let wants = known.host.is_connected && tells && is_on;
        if let Some(heard) = self.heard.get_mut(&id) {
            if !wants {
                heard.news = None;
            } else if heard.news.is_none() {
                heard.news = Some(Self::hear_news(&own.client, id, cx));
            }
        }
        known
    }

    fn hear_news(client: &Client, host: String, cx: &Context<Self>) -> Task<()> {
        let mut news = client.usage_news();
        cx.spawn(async move |this, cx| {
            while let Some(report) = news.next().await {
                let told = this.update(cx, |this, cx| {
                    this.usage
                        .update(cx, |usage, cx| usage.pushed(&host, report, cx));
                });
                if told.is_err() {
                    break;
                }
            }
        })
    }

    fn follow_active(&self, cx: &mut Context<Self>) {
        // It is written as soon as a workspace is opened.
        let active = paseo_screens::last_host(&*self.storage);
        self.usage
            .update(cx, |usage, cx| usage.set_active(active, cx));
    }

    /// The row asks for news only while somebody sees it.
    fn follow_shell(&self, window: &Window, cx: &mut Context<Self>) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let shell = shell.read(cx);
        let is_open = shell.is_sidebar_open(window) && !shell.has_front();
        let is_wanted = self
            .choices
            .read(cx)
            .settings()
            .sidebar_footer
            .shows_usage();
        self.row
            .update(cx, |row, cx| row.set_visible(is_open && is_wanted, cx));
        self.follow_active(cx);
    }

    fn follow_choices(&self, window: &Window, cx: &mut Context<Self>) {
        let is_shown = self
            .choices
            .read(cx)
            .settings()
            .sidebar_footer
            .shows_usage();
        self.usage
            .update(cx, |usage, cx| usage.set_in_sidebar(is_shown, cx));
        self.follow_shell(window, cx);
    }

    fn keep(&self, event: UsageEvent, cx: &mut Context<Self>) {
        let preferences = self.usage.read(cx).preferences().to_value();
        self.choices.update(cx, |choices, cx| {
            choices.change(
                |settings| match event {
                    UsageEvent::PreferencesChanged => settings.usage = preferences,
                    UsageEvent::ShowInSidebar(is_shown) => {
                        settings.sidebar_footer.show_usage(is_shown);
                    }
                },
                cx,
            );
        });
    }

    fn open(&self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = cx.new(|cx| UsageDialog::new(self.usage.clone(), cx));
        // Without a shell there is nothing to show it over.
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::DIALOG, dialog, window, cx);
        });
    }
}

/// Puts the usage into the sidebar and the settings, and opens it when the user asks for it.
pub(crate) fn follow(
    shell: &Entity<Shell>,
    choices: &Entity<Choices>,
    daemons: &Entity<Daemons>,
    settings: &Entity<SettingsScreen>,
    storage: &Rc<dyn Storage>,
    window: &mut Window,
    cx: &mut App,
) {
    let own = choices.read(cx).settings();
    let is_shown = own.sidebar_footer.shows_usage();
    let preferences = Preferences::read(&own.usage);
    let ways = Rc::new(Ways(daemons.downgrade()));
    let usage = cx.new(|_| Usage::new(ways, preferences, is_shown));
    let row = cx.new(|cx| UsageRow::new(usage.clone(), lines(&**storage), cx));
    shell.update(cx, |shell, cx| shell.draw_usage(row.clone().into(), cx));
    let pages = usage.clone();
    settings.update(cx, |settings, cx| {
        let make = move |host: &str, cx: &mut App| {
            let host = Some(host.to_owned());
            cx.new(|cx| UsagePage::new(pages.clone(), host, cx)).into()
        };
        settings.draw_usage(make, cx);
    });
    let follower = cx.new(|cx| {
        cx.observe_in(shell, window, |this: &mut Follower, _, window, cx| {
            this.follow_shell(window, cx);
        })
        .detach();
        cx.observe_window_bounds(window, |this, window, cx| this.follow_shell(window, cx))
            .detach();
        cx.observe_in(choices, window, |this, _, window, cx| {
            this.follow_choices(window, cx);
        })
        .detach();
        cx.observe(daemons, |this, _, cx| this.follow_hosts(cx))
            .detach();
        cx.subscribe(&usage, |this, _, event: &UsageEvent, cx| {
            this.keep(*event, cx)
        })
        .detach();
        cx.subscribe_in(
            &row,
            window,
            |this, _, event: &UsageRowEvent, window, cx| match event {
                UsageRowEvent::Open => this.open(window, cx),
                UsageRowEvent::Lines(lines) => keep_lines(&*this.storage, *lines),
            },
        )
        .detach();
        Follower {
            shell: shell.downgrade(),
            daemons: daemons.downgrade(),
            usage,
            row,
            choices: choices.clone(),
            storage: storage.clone(),
            heard: BTreeMap::new(),
        }
    });
    follower.update(cx, |this, cx| {
        this.follow_hosts(cx);
        this.follow_shell(window, cx);
    });
    // The shell keeps it.
    window
        .subscribe(shell, cx, move |_, asked: &Asked, window, cx| {
            if *asked == Asked::Usage {
                follower.update(cx, |this, cx| this.open(window, cx));
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use paseo_ui::storage::Memory;

    use super::*;

    #[test]
    fn the_lines_are_kept() {
        let storage = Memory::default();
        assert_eq!(lines(&storage), Lines::One);
        keep_lines(&storage, Lines::Two);
        assert_eq!(lines(&storage), Lines::Two);
        storage.write(LINES, "{");
        assert_eq!(lines(&storage), Lines::One);
    }
}
