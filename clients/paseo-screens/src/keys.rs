//! What the shortcuts of the app do with the workspaces and their tabs.

use gpui::prelude::*;
use gpui::{App, Context, Entity, Modifiers, Subscription, Window};
use paseo_shortcuts::{Action, Digit, Modifier, Press, shown_key};
use paseo_ui::shortcuts::{Answers, Numbers, Own, ShortcutStore, find_own, holds, platform};
use paseo_ui::storage::{Storage, storage};
use paseo_workspaces::switcher::{Direction, can_switch_to, candidates};
use paseo_workspaces::{ExplorerView, RECENT, Recent, Subject, Tabs, WorkspaceKey};
use paseo_workspaces_view::PaneKey;
use paseo_workspaces_view::{Held, RecentEvent, RecentView};

use crate::screens::{Clock, Screens};
use crate::themes::Themes;

/// Switching between the workspaces that were open last.
pub(crate) struct Switching {
    visited: Recent,
    pub(crate) view: Entity<RecentView>,
    /// It opens a workspace when it comes up.
    held: Option<Modifier>,
    _subscriptions: [Subscription; 2],
}

impl Switching {
    pub(crate) fn new(clock: Clock, window: &mut Window, cx: &mut Context<Screens>) -> Self {
        let view = cx.new(|cx| RecentView::new(move |cx| clock(cx), cx));
        let kept = storage(cx).read(RECENT);
        Self {
            _subscriptions: [
                cx.subscribe_in(&view, window, Screens::hear_switching),
                cx.observe_window_activation(window, |screens, window, cx| {
                    if !window.is_window_active() {
                        let view = &screens.switching.view;
                        view.update(cx, |view, cx| view.cancel(window, cx));
                    }
                }),
            ],
            visited: kept
                .and_then(|kept| Recent::read(&kept))
                .unwrap_or_default(),
            view,
            held: None,
        }
    }

    /// The last one first.
    pub(crate) fn visited(&self) -> impl Iterator<Item = &WorkspaceKey> {
        self.visited.iter()
    }

    pub(crate) fn visit(&mut self, key: &WorkspaceKey, storage: &dyn Storage) {
        if self.visited.visit(key) {
            storage.write(RECENT, &self.visited.written());
        }
    }
}

impl Answers for Screens {
    fn can_run(&self, action: Action, window: &Window, cx: &App) -> bool {
        match action {
            Action::JumpToWorkspace
            | Action::PreviousWorkspace
            | Action::NextWorkspace
            | Action::SwitchWorkspace
            | Action::SwitchWorkspaceBack => true,
            Action::NewWorkspace => self.host().is_some(),
            // Wherever the user gets to the settings.
            Action::NextTheme => {
                let shell = self.shell.upgrade();
                Themes::of(cx).is_some()
                    && shell.is_some_and(|shell| {
                        shell.read(cx).can_run(Action::ToggleSettings, window, cx)
                    })
            }
            Action::ToggleCommandCenter | Action::ShowArchived => self.host().is_some(),
            Action::SearchFiles => {
                self.is_in_front(cx) && self.page.is_some() || self.open_one(cx).is_some()
            }
            Action::NewAgent
            | Action::NewTerminal
            | Action::ShowFiles
            | Action::ShowChanges
            | Action::CloseTab
            | Action::JumpToTab
            | Action::PreviousTab
            | Action::NextTab
            | Action::NewTab => self.open_one(cx).is_some(),
            Action::NewBrowser => self.open_one(cx).is_some() && self.browsing.is_possible(cx),
            _ if PaneKey::of(action).is_some() => self.open_one(cx).is_some(),
            Action::ReopenTab => self
                .open_one(cx)
                .is_some_and(|key| self.closed.has_any(key)),
            Action::ArchiveWorkspace => {
                self.is_selecting(window, cx) || self.open_one(cx).is_some()
            }
            Action::UndoArchiveWorkspace => self.offers_undo(),
            Action::PinWorkspace => {
                let own = self.open_one(cx).and_then(|key| self.known_workspace(key));
                own.is_some_and(|own| own.is_pinned().is_some())
            }
            Action::FocusMessage | Action::InterruptAgent => {
                self.is_in_front(cx) && self.shown_box().is_some()
            }
            _ => false,
        }
    }

    fn run(
        &mut self,
        action: Action,
        digit: Option<Digit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.answer_in_new_tab(action, cx) {
            return true;
        }
        if let Some(key) = PaneKey::of(action) {
            self.press_pane_key(key, window, cx);
            return true;
        }
        match action {
            Action::ToggleCommandCenter => self.toggle_center(window, cx),
            Action::ShowArchived => self.show_archive(window, cx),
            Action::NextTheme => {
                let next = Themes::of(cx).map(|own| own.chosen().next());
                if let Some(next) = next {
                    Themes::choose(next, window, cx);
                }
            }
            Action::JumpToWorkspace => {
                let list = self.list.read(cx).list();
                let key = digit.and_then(|digit| list.numbered(digit.get()));
                return self.switch_to(key.cloned(), window, cx);
            }
            Action::PreviousWorkspace => return self.go_beside(Direction::Previous, window, cx),
            Action::NextWorkspace => return self.go_beside(Direction::Next, window, cx),
            Action::SwitchWorkspace => return self.cycle(Direction::Next, window, cx),
            Action::SwitchWorkspaceBack => return self.cycle(Direction::Previous, window, cx),
            Action::NewWorkspace if self.is_in_front(cx) => self.press_new_workspace(window, cx),
            Action::NewWorkspace => self.new_workspace(window, cx),
            Action::SearchFiles if self.page.is_some() => {
                self.press_new_workspace(window, cx);
            }
            Action::SearchFiles => self.look_for_files(window, cx),
            Action::NewTab => self.new_tab(window, cx),
            Action::NewAgent => self.new_agent(window, cx),
            Action::NewTerminal => self.new_terminal(None, window, cx),
            Action::NewBrowser => self.new_browser(None, window, cx),
            Action::ShowFiles => self.open_view(ExplorerView::Files, window, cx),
            Action::ShowChanges => self.open_view(ExplorerView::Changes, window, cx),
            Action::CloseTab => self.close_shown(window, cx),
            Action::ReopenTab => self.reopen_last(window, cx),
            Action::JumpToTab => {
                let place = digit.map(|digit| digit.get() - 1);
                let tab = place.and_then(|place| self.tabs_of_open().get(place).cloned());
                if let Some(tab) = tab {
                    self.go_to_tab(&tab, window, cx);
                }
            }
            Action::PreviousTab => self.go_to_tab_beside(Direction::Previous, window, cx),
            Action::NextTab => self.go_to_tab_beside(Direction::Next, window, cx),
            Action::ArchiveWorkspace if self.is_selecting(window, cx) => {
                self.archive_selected(window, cx);
            }
            Action::ArchiveWorkspace => {
                if let Some(key) = self.selected.clone() {
                    self.archive(&key, window, cx);
                }
            }
            Action::UndoArchiveWorkspace => self.undo_last_archive(cx),
            Action::PinWorkspace => {
                let open = self.open_one(cx).cloned();
                return open.is_some_and(|key| self.toggle_pin(&key, cx));
            }
            Action::FocusMessage | Action::InterruptAgent => {
                let Some(own) = self.shown_box() else {
                    return false;
                };
                own.update(cx, |own, cx| match action {
                    Action::FocusMessage => own.focus(window, cx),
                    _ => own.escape(window, cx),
                });
            }
            _ => return false,
        }
        true
    }

    fn hear_first(&mut self, press: &Press, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let view = self.switching.view.clone();
        if !view.read(cx).is_shown() && self.hear_enter(press, window, cx) {
            return true;
        }
        if view.read(cx).is_shown() && press.key != "Escape" {
            let own = [Action::SwitchWorkspace, Action::SwitchWorkspaceBack];
            match find_own(press, &own, cx) {
                Own::Runs(action) => return Answers::run(self, action, None, window, cx),
                Own::Waits => return true,
                Own::Passes => {}
            }
        }
        view.update(cx, |view, cx| view.press(press, window, cx))
    }

    fn hold(&mut self, now: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        let view = &self.switching.view;
        let is_up = self.switching.held.is_some_and(|held| !holds(now, held));
        if is_up && view.read(cx).is_open() {
            view.update(cx, |view, cx| view.let_go(window, cx));
        }
    }
}

impl Screens {
    /// And not behind the settings.
    pub(crate) fn is_in_front(&self, cx: &App) -> bool {
        let shell = self.shell.upgrade();
        !shell.is_some_and(|shell| shell.read(cx).has_front())
    }

    /// The workspace that is to see.
    pub(crate) fn open_one(&self, cx: &App) -> Option<&WorkspaceKey> {
        let is_there = self.is_in_front(cx) && !self.lacks_workspace();
        self.selected.as_ref().filter(|_| is_there)
    }

    /// Of the pane that the user is with.
    fn tabs_of_open(&self) -> &[Subject] {
        let tabs = self.selected.as_ref().and_then(|key| self.tabs.get(key));
        tabs.map_or(&[], Tabs::row)
    }

    pub(crate) fn go_to_tab(&mut self, tab: &Subject, window: &mut Window, cx: &mut Context<Self>) {
        self.await_no_agent();
        if let Some(tabs) = self.open_tabs() {
            tabs.select(tab);
        }
        self.attention.focus();
        self.show(window, cx);
    }

    /// After the last one comes the first.
    fn go_to_tab_beside(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs = self.tabs_of_open();
        let now = tabs.iter().position(|tab| Some(tab) == self.shown_tab());
        let step = match direction {
            Direction::Next => 1,
            Direction::Previous => tabs.len().saturating_sub(1),
        };
        let place = (now.unwrap_or(0) + step).checked_rem(tabs.len());
        if let Some(tab) = place.map(|place| tabs[place].clone()) {
            self.go_to_tab(&tab, window, cx);
        }
    }

    /// False if there is none.
    fn switch_to(
        &mut self,
        key: Option<WorkspaceKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(key) = key else {
            return false;
        };
        self.visit(key, window, cx);
        self.show(window, cx);
        true
    }

    fn go_beside(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let list = self.list.read(cx).list();
        let key = list.beside(self.selected.as_ref(), direction).cloned();
        self.switch_to(key, window, cx)
    }

    fn cycle(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let action = match direction {
            Direction::Next => Action::SwitchWorkspace,
            Direction::Previous => Action::SwitchWorkspaceBack,
        };
        let on = platform(cx);
        let (modifier, key) = {
            let shortcuts = ShortcutStore::of(cx).shortcuts().read(cx);
            (
                shortcuts.held_until(action, on),
                shortcuts.only_key(Action::SwitchWorkspace, on),
            )
        };
        let held = modifier.map(|modifier| Held {
            modifier: modifier.shown(on.is_mac).into(),
            cycle: key.map(|key| shown_key(&key).into()),
        });
        let current = self.open_one(cx).cloned();
        let going = self.all_going();
        let hosts = self.told_hosts(&going);
        let visited = &self.switching.visited;
        let offered = || candidates(&hosts, visited, current.as_ref());
        let view = self.switching.view.clone();
        let was_open = view.read(cx).is_open();
        let is_open = view.update(cx, |view, cx| {
            view.cycle(direction, held, current.as_ref(), offered, window, cx)
        });
        if is_open && !was_open {
            self.switching.held = modifier;
            Numbers::of(cx).update(cx, Numbers::hide);
        }
        is_open
    }

    /// Without a key that is held.
    pub(crate) fn switch_until_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.open_one(cx).cloned();
        let going = self.all_going();
        let hosts = self.told_hosts(&going);
        let offered = candidates(&hosts, &self.switching.visited, current.as_ref());
        self.switching.held = None;
        self.switching.view.update(cx, |view, cx| {
            view.show_until_chosen(current.as_ref(), offered, window, cx);
        });
    }

    fn hear_switching(
        &mut self,
        _: &Entity<RecentView>,
        event: &RecentEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let RecentEvent::Open(key) = event;
        let going = self.all_going();
        let hosts = self.told_hosts(&going);
        if can_switch_to(&hosts, key) {
            self.switch_to(Some(key.clone()), window, cx);
        }
    }
}
