//! The forms in which the user adds a daemon.

use gpui::prelude::*;
use gpui::{Context, Entity, Window};
use paseo_hosts_view::names::WAYS;
use paseo_hosts_view::{AddRemoteSsh, Back, Connect, Connecting, PairLink, Way, Ways};

use super::{Agreed, Daemons};

impl Daemons {
    /// Lists the ways to add a daemon.
    pub(super) fn ask_how(&self, window: &mut Window, cx: &mut Context<Self>) {
        let ways = cx.new(|_| Ways);
        cx.subscribe_in(&ways, window, |daemons, _, way, window, cx| match way {
            Way::Direct => daemons.ask_where(window, cx),
            Way::RemoteSsh => daemons.ask_for_ssh(window, cx),
            Way::PairingLink => daemons.ask_for_link(window, cx),
        })
        .detach();
        // Without the shell nobody can see them.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.open_sheet(WAYS, ways, window, cx));
    }

    pub(super) fn ask_for_ssh(&self, window: &mut Window, cx: &mut Context<Self>) {
        let form = cx.new(|cx| AddRemoteSsh::new(window, cx));
        self.open_form(form, window, cx);
    }

    pub(super) fn ask_for_link(&self, window: &mut Window, cx: &mut Context<Self>) {
        let form = cx.new(|cx| PairLink::new(window, cx));
        self.open_form(form, window, cx);
    }

    pub(super) fn open_form<F: Connecting>(
        &self,
        form: Entity<F>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agreed = Agreed::default();
        cx.subscribe_in(
            &form,
            window,
            move |daemons, form, Connect(target), window, cx| {
                daemons.try_out(form, target.clone(), &agreed, window, cx);
            },
        )
        .detach();
        cx.subscribe_in(&form, window, |daemons, _, _: &Back, window, cx| {
            daemons.ask_how(window, cx);
        })
        .detach();
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.open_sheet(F::NAME, form, window, cx));
    }
}
