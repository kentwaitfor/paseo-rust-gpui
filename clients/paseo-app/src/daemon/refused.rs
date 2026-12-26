//! The sheet about a host whose daemon refuses the app, in which the user can give another
//! password. As in Paseo, the app keeps that before it knows whether the daemon takes it.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Subscription, Window};
use paseo_client::connection::State;
use paseo_client::hello::Rejection;
use paseo_hosts::{CANNOT_CONNECT, Password, Refusal, ServerId};
use paseo_hosts_view::names::REFUSED;
use paseo_hosts_view::{RefusedHost, Reply};
use paseo_screens::Daemon as _;
use paseo_ui::shell::{AboutRefusal, RefusalWanted};

use super::{Daemons, LinkId, Shared, Unreached, host_id, reach};

/// How long the user waits at most to hear whether the daemon takes the password.
const PATIENCE: Duration = Duration::from_secs(10);

pub(super) struct Sheet {
    host: ServerId,
    view: Entity<RefusedHost>,
    _heard: Subscription,
}

fn refusal_of(why: &Rejection, host: &str) -> Refusal {
    Refusal::new(&why.reason, &why.accepts, why.message.as_deref(), host)
}

impl Daemons {
    /// There is news of this link.
    pub(super) fn hear_refusal(&mut self, id: LinkId, state: &State, cx: &App) {
        let Some(link) = self.links.get(&id) else {
            return;
        };
        let Some(host) = self.hosts.read(cx).at(&link.connection) else {
            return;
        };
        let host = host.server_id().clone();
        match (state, link.client.status().rejection) {
            (State::Connected, _) => self.refusals.connected(&host),
            (State::Disconnected { .. } | State::Closed, Some(why)) => {
                if self
                    .followed(&host)
                    .is_some_and(|own| own.0.tried_again.take())
                {
                    self.refusals.try_anew(&host);
                }
                self.refusals.refused(&host, why);
            }
            _ => {}
        }
    }

    /// Of the hosts that the app does not know any more.
    pub(super) fn forget_refusals(&mut self, cx: &App) {
        let hosts = self.hosts.read(cx);
        self.refusals
            .keep(|host| hosts.find(host.as_str()).is_some());
    }

    fn followed(&self, host: &ServerId) -> Option<Shared> {
        let shown = self.shown.as_ref()?;
        Some(Shared(shown.hosts.at(&host_id(host))?.own.clone()))
    }

    /// The host that the user looks at: that of the open workspace, or of the page in the settings.
    fn host_to_see(&self, cx: &App) -> Option<ServerId> {
        let shell = self.shell.upgrade()?;
        if shell.read(cx).has_front() {
            return self.settings.read(cx).host_to_see(cx).cloned();
        }
        let screens = self.shown.as_ref()?.screens.read(cx);
        ServerId::new(&screens.host_to_see()?.0)
    }

    /// Opens or closes the sheet, or tells it what is new.
    pub(super) fn show_refusal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.host_to_see(cx);
        let shown = self.refusals.shown(active.as_ref()).cloned();
        if let Some(old) = self
            .refused
            .take_if(|open| shown.as_ref() != Some(&open.host))
        {
            old.view.update(cx, |view, cx| view.finish(cx));
        }
        let Some(host) = shown else {
            return;
        };
        // Nobody knows why while it tries again.
        let Some(why) = self.refusals.why(&host) else {
            return;
        };
        let hosts = self.hosts.read(cx);
        let known = hosts.find(host.as_str());
        let name = known.map_or(host.as_str(), paseo_hosts::Host::label);
        let (name, refusal) = (name.to_owned(), refusal_of(why, name));
        if let Some(open) = &self.refused {
            open.view
                .update(cx, |view, cx| view.follow(name, refusal, cx));
            return;
        }
        let view = cx.new(|cx| RefusedHost::new(name, refusal, window, cx));
        let own = host.clone();
        let heard = cx.subscribe_in(&view, window, move |daemons, _, reply, window, cx| {
            daemons.answer_refusal(&own, reply, window, cx);
        });
        self.refused = Some(Sheet {
            host,
            view: view.clone(),
            _heard: heard,
        });
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet_over(REFUSED, view, window, cx);
        });
    }

    /// The user pressed a button about a refusal somewhere else.
    pub(super) fn want_refusal(
        &mut self,
        wanted: &RefusalWanted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = ServerId::new(&wanted.host) else {
            return;
        };
        match wanted.wish {
            AboutRefusal::Show => {
                self.refusals.ask(&host);
                self.show_refusal(window, cx);
            }
            AboutRefusal::Retry => {
                if let Some(own) = self.followed(&host) {
                    own.reach_again();
                }
            }
        }
    }

    fn answer_refusal(
        &mut self,
        host: &ServerId,
        reply: &Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match reply {
            Reply::Dismiss => {
                self.refusals.dismiss(host);
                // It leaves by itself.
                self.refused = None;
                return self.show_refusal(window, cx);
            }
            Reply::Password(password) => {
                self.refusals.begin(host);
                self.change_password(host, password, window, cx);
            }
            Reply::Retry => self.refusals.begin(host),
        }
        self.try_again(host.clone(), window, cx);
    }

    /// The links with the old password end, in the other windows too.
    fn change_password(
        &mut self,
        host: &ServerId,
        password: &Password,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hosts.update(cx, |hosts, cx| {
            hosts.change(
                |hosts, now| {
                    let known = hosts.hosts().iter().find(|own| own.server_id() == host);
                    if known.and_then(paseo_hosts::Host::password) != Some(password) {
                        hosts.set_password(host, password.clone(), now);
                    }
                },
                cx,
            );
        });
        self.follow_hosts(window, cx);
    }

    /// Connects, and tells the sheet how that went.
    fn try_again(&mut self, host: ServerId, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.best_link(&host, None, cx);
        let Some(link) = link.and_then(|id| self.links.get(&id)) else {
            let nothing = Unreached::Failed {
                reason: String::new(),
                last: None,
            };
            return self.end_attempt(&host, Err(nothing), window, cx);
        };
        let client = link.client.clone();
        client.came_to_front();
        cx.spawn_in(window, async move |daemons, cx| {
            let answer = reach(&client, PATIENCE, cx.background_executor()).await;
            let _ = daemons.update_in(cx, |daemons, window, cx| {
                daemons.end_attempt(&host, answer, window, cx);
            });
        })
        .detach();
    }

    fn end_attempt(
        &mut self,
        host: &ServerId,
        answer: Result<(), Unreached>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.refused.as_ref().filter(|open| open.host == *host);
        let view = open.map(|open| open.view.clone());
        match answer {
            Ok(()) => {
                self.refusals.end(host);
                self.refusals.connected(host);
            }
            Err(Unreached::Refused(why)) => {
                let is_wrong = why.reason == "incorrect_password";
                self.refusals.refused(host, why);
                self.refusals.end(host);
                if let Some(view) = view {
                    view.update(cx, |view, cx| view.refuse(is_wrong, window, cx));
                }
            }
            Err(Unreached::Failed { last, .. }) => {
                self.refusals.fail(host);
                // Paseo tells only of the last error.
                let why = last.filter(|why| !why.trim().is_empty());
                let why = why.unwrap_or_else(|| CANNOT_CONNECT.into());
                if let Some(view) = view {
                    view.update(cx, |view, cx| view.fail(why, cx));
                }
            }
        }
        self.show_refusal(window, cx);
    }
}
