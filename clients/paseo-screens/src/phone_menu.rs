//! What the menu in the header offers in a narrow window only.

use gpui::{Context, Entity, Window};
use paseo_git_actions::Archiving;
use paseo_workspaces_view::{HeaderView, NewTabs, PhoneOffers, TabsEvent};

use crate::screens::Screens;

impl Screens {
    pub(crate) fn offer_on_phones(&self, new: &NewTabs, cx: &mut Context<Self>) {
        let tabs = self.selected.as_ref().and_then(|key| self.tabs.get(key));
        let pane = tabs.map(|tabs| tabs.paned().panes().focused());
        let offers = PhoneOffers {
            is_in_focus_mode: self.wants_focus_mode,
            pane: pane.and_then(|pane| self.paned.offers_of(pane, cx)),
            reopens: (self.selected.as_ref()).is_some_and(|key| self.closed.has_any(key)),
            archives: self.archiving() == Archiving::Possible,
            profiles: new.profiles.clone(),
            is_making_terminal: new.is_making_terminal,
        };
        self.header
            .update(cx, |header, cx| header.offer_on_phones(offers, cx));
    }

    /// Those of its events that are about tabs.
    pub(crate) fn hear_phone_menu(
        &mut self,
        _: &Entity<HeaderView>,
        event: &TabsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hear_tabs(event, window, cx);
    }

    /// Of the pane with the focus.
    pub(crate) fn toggle_maximized(&self, cx: &mut Context<Self>) {
        let tabs = self.selected.as_ref().and_then(|key| self.tabs.get(key));
        if let Some(tabs) = tabs {
            self.paned
                .toggle_maximized(tabs.paned().panes().focused(), cx);
        }
        self.offer_new_tabs(cx);
    }
}
