//! Web pages in tabs.

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Global, Subscription, Window};
use jiff::Timestamp;
use paseo_attachments::written_out;
use paseo_browser::{Address, BrowserId};
use paseo_browser_view::{BrowserEvent, BrowserPane, BrowserTabs, Start};
use paseo_ui::content::Picture;
use paseo_workspaces::{State, Subject, Tab};
use paseo_workspaces_view::PageIcons;
use uuid::Uuid;

use crate::screens::Screens;

/// All windows show the same pages.
struct Shared(Entity<BrowserTabs>);

impl Global for Shared {}

/// Lets all windows show web pages, in the program that `start` starts. Call it before the first one
/// opens. Without it, nothing offers them.
pub fn browse_with(start: Start, cx: &mut App) {
    let tabs = cx.new(|cx| BrowserTabs::new(Some(start), cx));
    cx.set_global(Shared(tabs));
}

fn shared(cx: &mut App) -> Entity<BrowserTabs> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let tabs = cx.new(|cx| BrowserTabs::new(None, cx));
    cx.set_global(Shared(tabs.clone()));
    tabs
}

/// What a window has of them.
pub(crate) struct Browsing {
    tabs: Entity<BrowserTabs>,
    /// Of the tabs that the user has seen.
    panes: BTreeMap<String, Entity<BrowserPane>>,
    /// The pictures that show, as they arrived.
    icons: BTreeMap<String, String>,
    is_covered: bool,
    _hearing: Subscription,
}

impl Browsing {
    pub(crate) fn new(window: &Window, cx: &mut Context<Screens>) -> Self {
        let tabs = shared(cx);
        cx.default_global::<PageIcons>();
        Self {
            _hearing: cx.subscribe_in(&tabs, window, Screens::hear_browsers),
            tabs,
            panes: BTreeMap::new(),
            icons: BTreeMap::new(),
            is_covered: false,
        }
    }

    /// Whether this app can show web pages at all.
    pub(crate) fn is_possible(&self, cx: &App) -> bool {
        self.tabs.read(cx).is_possible()
    }

    pub(crate) fn pane(&self, id: &str) -> Option<&Entity<BrowserPane>> {
        self.panes.get(id)
    }

    /// Makes a page that no tab shows yet.
    pub(crate) fn open(&self, address: Option<&str>, cx: &mut App) -> Subject {
        let id = Uuid::new_v4().to_string();
        let now = Timestamp::now().as_millisecond();
        self.tabs.update(cx, |tabs, cx| {
            tabs.open(BrowserId(id.clone()), address, now, cx);
        });
        Subject::Browser(id)
    }

    /// The page goes with its tab.
    pub(crate) fn close(&mut self, id: &str, cx: &mut App) {
        self.panes.remove(id);
        self.tabs
            .update(cx, |tabs, cx| tabs.close(&BrowserId(id.into()), cx));
    }

    fn show_icon(&mut self, id: &str, cx: &mut App) {
        let icon = self.tabs.read(cx).icon(&BrowserId(id.into()));
        if self.icons.get(id).map(String::as_str) == icon {
            return;
        }
        let icon = icon.map(str::to_owned);
        let bytes = icon.as_ref();
        let bytes = bytes.and_then(|png| written_out(&format!("data:image/png;base64,{png}")));
        let picture = bytes.map(|bytes| Picture::read(bytes, &cx.svg_renderer()));
        cx.global_mut::<PageIcons>().show(id, picture);
        match icon {
            Some(icon) => self.icons.insert(id.into(), icon),
            None => self.icons.remove(id),
        };
    }

    /// Gives the tab of a web page what that says of itself.
    pub(crate) fn look_at(&mut self, tab: &mut Tab, cx: &mut App) {
        let Subject::Browser(id) = &tab.subject else {
            return;
        };
        self.show_icon(id, cx);
        let known = self.tabs.read(cx).get(&BrowserId(id.clone()));
        let blank = Address::blank();
        let address = known.map_or(&blank, |known| &known.address);
        tab.title = Some(known.map_or_else(|| blank.place(), |known| known.label()));
        tab.address = Some(address.as_str().to_owned());
        let loads = known.is_some_and(|known| known.is_loading);
        tab.state = loads.then_some(State::Running);
    }
}

impl Screens {
    /// Opens one in the pane with the focus.
    pub(crate) fn new_browser(
        &mut self,
        address: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected.is_none() || !self.browsing.is_possible(cx) {
            return;
        }
        let page = self.browsing.open(address, cx);
        self.await_no_agent();
        if let Some(tabs) = self.open_tabs() {
            tabs.go_to(page);
        }
        self.show(window, cx);
    }

    /// Those that are to see are there, and those without a tab go.
    pub(crate) fn show_browsers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let of = |tab: &Subject| match tab {
            Subject::Browser(id) => Some(id.clone()),
            _ => None,
        };
        let alive: Vec<_> = self.tabs.values().flat_map(|tabs| tabs.alive()).collect();
        let is_alive = |id: &String| alive.iter().any(|tab| of(tab).as_ref() == Some(id));
        self.browsing.panes.retain(|id, _| is_alive(id));
        for id in self.seen_tabs().iter().filter_map(|tab| of(&tab.subject)) {
            if !self.browsing.panes.contains_key(&id) {
                let (tabs, own) = (self.browsing.tabs.clone(), BrowserId(id.clone()));
                let pane = cx.new(|cx| BrowserPane::new(tabs, own, window, cx));
                self.browsing.panes.insert(id, pane);
            }
        }
        self.wake_page(cx);
    }

    /// Something else is in front of the workspace, such as the settings, or not any more.
    pub(crate) fn cover_page(&mut self, is_covered: bool, cx: &mut Context<Self>) {
        self.browsing.is_covered = is_covered;
        self.wake_page(cx);
    }

    /// Keys such as the one that loads a page again are only for the page that the user is with.
    fn wake_page(&self, cx: &mut Context<Self>) {
        let shown = match self.shown_tab() {
            Some(Subject::Browser(id)) if !self.browsing.is_covered => Some(id),
            _ => None,
        };
        for (id, pane) in &self.browsing.panes {
            let is_active = shown == Some(id);
            pane.update(cx, |pane, _| pane.set_active(is_active));
        }
    }

    fn hear_browsers(
        &mut self,
        _: &Entity<BrowserTabs>,
        event: &BrowserEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            BrowserEvent::Changed(_) | BrowserEvent::Program => self.show_tabs(cx),
            // The page is with its pane or its own window then.
            BrowserEvent::Drawn(_)
            | BrowserEvent::Wants { .. }
            | BrowserEvent::Window { .. }
            | BrowserEvent::ToFront(_) => {}
            // As in Paseo, it opens where the user is.
            BrowserEvent::WantsTab { from, address } => {
                let from = Subject::Browser(from.0.clone());
                if self.open_tabs().is_some_and(|tabs| tabs.has(&from)) {
                    self.new_browser(Some(address.as_str()), window, cx);
                }
            }
        }
    }
}
