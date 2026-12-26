//! What a window shows of the daemon that the app starts.

use gpui::prelude::*;
use gpui::{App, Context, Entity, Subscription, Window};
use paseo_client::connection::State;
use paseo_help_view::{FailedStart, Retry};

use super::Daemons;
use crate::local_daemon::{ForSettings, Local, Start};

pub(super) struct Follows {
    local: Option<Entity<Local>>,
    failed: Option<(Entity<FailedStart>, Subscription)>,
    _follow: Option<Subscription>,
}

impl Follows {
    pub(super) fn new(
        local: Option<Entity<Local>>,
        window: &mut Window,
        cx: &mut Context<Daemons>,
    ) -> Self {
        let follow = local.as_ref().map(|local| {
            cx.observe_in(local, window, |daemons, _, _, cx| daemons.follow_local(cx))
        });
        Self {
            local,
            failed: None,
            _follow: follow,
        }
    }

    pub(super) fn waits(&self, cx: &App) -> bool {
        let local = self.local.as_ref();
        local.is_some_and(|local| *local.read(cx).start() != Start::Over)
    }
}

impl Daemons {
    #[cfg(test)]
    pub(crate) const fn says_why_it_failed(&self) -> bool {
        self.local.failed.is_some()
    }

    /// Tells the settings, and shows the logo while the daemon starts or why it did not.
    pub(super) fn follow_local(&mut self, cx: &mut Context<Self>) {
        let Some(local) = self.local.local.clone() else {
            return;
        };
        let (host, start) = {
            let local = local.read(cx);
            (local.host().clone(), local.start().clone())
        };
        self.settings.update(cx, |settings, cx| {
            settings.set_local_daemon(Some(ForSettings::of(&local)), host, cx);
        });
        let state = |link: &super::Link| link.client.status().state;
        // As in Paseo, one daemon that answers is enough.
        if self
            .links
            .values()
            .any(|link| state(link) == State::Connected)
        {
            return;
        }
        match start {
            Start::Running => {
                self.local.failed = None;
                let _ = self.shell.update(cx, |shell, cx| shell.start_again(cx));
            }
            Start::Failed { why, log } => {
                if self.local.failed.is_some() {
                    return;
                }
                let page = cx.new(|cx| FailedStart::new(why, log, cx));
                let retry = cx.subscribe(&page, move |_, _, _: &Retry, cx| {
                    local.update(cx, Local::start_if_wanted);
                });
                let view = page.clone().into();
                self.local.failed = Some((page, retry));
                let _ = self
                    .shell
                    .update(cx, |shell, cx| shell.fail_start(view, cx));
            }
            Start::Over => {
                let mut is_hopeless = self.links.is_empty();
                for link in self.links.values() {
                    let status = link.client.status();
                    // One that refuses the app does so again. The others need not wait for their
                    // next try, because the daemon may be there now.
                    is_hopeless |= status.rejection.is_some() && self.is_first(link, cx);
                    if matches!(status.state, State::Disconnected { .. }) {
                        link.client.came_to_front();
                    }
                }
                if is_hopeless {
                    let _ = self.shell.update(cx, |shell, cx| shell.welcome(cx));
                }
            }
        }
    }
}
