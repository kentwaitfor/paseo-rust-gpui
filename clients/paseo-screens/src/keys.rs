//! What the shortcuts of the app do with the workspaces and their tabs.

use gpui::prelude::*;
use gpui::{Context, Entity, Modifiers, Subscription, Window};
use paseo_shortcuts::{Action, Digit, Modifier, Press, shown_key};
use paseo_ui::shortcuts::{Answers, Numbers, Own, ShortcutStore, find_own, holds, platform};
use paseo_ui::storage::{Storage, storage};
use paseo_workspaces::switcher::{Direction, can_switch_to, candidates};
use paseo_workspaces::{RECENT, Recent, WorkspaceKey};
use paseo_workspaces_view::{Held, RecentEvent, RecentView};

use crate::screens::{Clock, Screens};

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
    fn can_run(&self, action: Action, _: &Window, cx: &gpui::App) -> bool {
        match action {
            Action::JumpToWorkspace
            | Action::PreviousWorkspace
            | Action::NextWorkspace
            | Action::SwitchWorkspace
            | Action::SwitchWorkspaceBack => true,
            Action::ToggleCommandCenter | Action::ShowArchived | Action::SearchFiles => {
                self.told.host.is_some()
            }
            Action::NewTerminal | Action::CloseTab => self.open_one(cx).is_some(),
            Action::PinWorkspace => {
                let own = self.open_one(cx).and_then(|key| self.known(key));
                own.is_some_and(|own| own.is_pinned().is_some())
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
        match action {
            Action::ToggleCommandCenter => {
                self.toggle_center(window, cx);
                true
            }
            Action::ShowArchived => {
                self.show_archive(window, cx);
                true
            }
            Action::SearchFiles => {
                self.search_files(window, cx);
                true
            }
            Action::JumpToWorkspace => {
                let list = self.list.read(cx).list();
                let key = digit.and_then(|digit| list.numbered(digit.get()));
                self.switch_to(key.cloned(), window, cx)
            }
            Action::PreviousWorkspace => self.go_beside(Direction::Previous, window, cx),
            Action::NextWorkspace => self.go_beside(Direction::Next, window, cx),
            Action::SwitchWorkspace => self.cycle(Direction::Next, window, cx),
            Action::SwitchWorkspaceBack => self.cycle(Direction::Previous, window, cx),
            Action::NewTerminal => {
                self.new_terminal(window, cx);
                true
            }
            Action::CloseTab => {
                self.close_shown(window, cx);
                true
            }
            Action::PinWorkspace => {
                let open = self.open_one(cx).cloned();
                open.is_some_and(|key| self.toggle_pin(&key, cx))
            }
            _ => false,
        }
    }

    fn hear_first(&mut self, press: &Press, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let view = self.switching.view.clone();
        if view.read(cx).is_shown() && press.key != "Escape" {
            let own = [Action::SwitchWorkspace, Action::SwitchWorkspaceBack];
            match find_own(press, &own, cx) {
                Own::Runs(action) => return self.run(action, None, window, cx),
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
    /// The workspace that is to see, and not behind the settings.
    pub(crate) fn open_one(&self, cx: &gpui::App) -> Option<&WorkspaceKey> {
        let shell = self.shell.upgrade();
        let is_covered = shell.is_some_and(|shell| shell.read(cx).has_front());
        self.selected.as_ref().filter(|_| !is_covered)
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
        self.go_to(key, window, cx);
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
        let id = self.host();
        let host = id
            .as_ref()
            .map(|id| self.told.as_host(id, &self.activities));
        let visited = &self.switching.visited;
        let offered = || candidates(host.as_slice(), visited, current.as_ref());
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
        let id = self.host();
        let host = id
            .as_ref()
            .map(|id| self.told.as_host(id, &self.activities));
        let offered = candidates(host.as_slice(), &self.switching.visited, current.as_ref());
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
        let id = self.host();
        let host = id
            .as_ref()
            .map(|id| self.told.as_host(id, &self.activities));
        if can_switch_to(host.as_slice(), key) {
            self.switch_to(Some(key.clone()), window, cx);
        }
    }
}
