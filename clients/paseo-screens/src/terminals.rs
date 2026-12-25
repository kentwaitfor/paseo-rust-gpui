//! What the user does with the tabs of terminals: opening, naming and closing them.

use std::collections::BTreeSet;

use gpui::prelude::*;
use gpui::{App, ClipboardItem, Context, KeyBinding, NoAction, Task, WeakEntity, Window, actions};
use paseo_client::directory::Progress;
use paseo_client::terminals::{List, Place, Terminal};
use paseo_ui::question::{self, Question};
use paseo_ui::rename::Rename;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{Closing, Subject, WorkspaceKey, closable};

use crate::names;
use crate::screens::Screens;
use crate::terminal::default_colors;

actions!(workspace, [NewTerminal, CloseTab]);

/// Of the title of a terminal.
const MOST_LETTERS: usize = 200;

/// Sets up the keys that work everywhere in the app.
pub fn init(cx: &mut App) {
    // The first is how it is written, and the second what some systems tell.
    let new = |keys| KeyBinding::new(keys, NewTerminal, None);
    cx.bind_keys(["ctrl-shift-`", "ctrl-~"].map(new));
    let is_mac = *cx.global::<Keyboard>() == Keyboard::Mac;
    // A browser keeps the usual keys for its own tabs.
    let close = match (cfg!(target_family = "wasm"), is_mac) {
        (true, _) => "alt-shift-w",
        (false, true) => "cmd-w",
        (false, false) => "ctrl-w",
    };
    cx.bind_keys([
        KeyBinding::new(close, CloseTab, None),
        // The program in a terminal needs it.
        KeyBinding::new("ctrl-w", NoAction, Some("Terminal")),
    ]);
}

/// A terminal that the user wants in a workspace.
pub(crate) enum Making {
    /// It is asked for once the daemon is there.
    Waits,
    Asked(Task<()>),
}

impl Screens {
    /// The keys work wherever the focus is.
    pub(crate) fn hear_keys(window: &Window, cx: &mut Context<Self>) {
        fn hear<A: gpui::Action>(
            act: fn(&mut Screens, &mut Window, &mut Context<Screens>),
            window: &Window,
            cx: &mut Context<Screens>,
        ) {
            let (window, screens) = (window.window_handle(), cx.weak_entity());
            App::on_action(cx, move |_: &A, cx| {
                let screens: WeakEntity<Screens> = screens.clone();
                // The window is busy with the key.
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        screens.update(cx, |screens, cx| act(screens, window, cx))
                    });
                });
            });
        }
        hear::<NewTerminal>(Self::new_terminal, window, cx);
        hear::<CloseTab>(Self::close_shown, window, cx);
    }

    fn close_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shown) = self.shown_tab().cloned() {
            self.close_tabs(Closing::Itself, &shown, window, cx);
        }
    }

    /// Where terminals of the open workspace start, if the daemon said so.
    pub(crate) fn place(&self) -> Option<Place> {
        let said = self.workspace()?;
        Some(Place {
            workspace: said.id.clone(),
            folder: said.workspace_directory.clone()?,
        })
    }

    /// Only one at a time for each workspace.
    pub(crate) fn new_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.selected.clone() else {
            return;
        };
        if self.making.contains_key(&key) {
            return;
        }
        let is_known = self.workspace().is_some()
            && self.told.directory.workspaces_progress == Progress::Ready;
        if is_known && self.place().is_none() {
            toast::show(Toast::error("Workspace path is not available yet"), cx);
            return;
        }
        self.making.insert(key, Making::Waits);
        if !self.make_terminal(window, cx) {
            let text = "Preparing workspace, opening terminal when ready...";
            toast::show(Toast::new(text), cx);
        }
    }

    /// Asks for the terminal that the open workspace waits for. False if it has to go on waiting.
    pub(crate) fn make_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(key) = self.selected.clone() else {
            return false;
        };
        let Some(Making::Waits) = self.making.get(&key) else {
            return false;
        };
        let Some(place) = self.place().filter(|_| self.told.is_connected) else {
            return false;
        };
        let colors = default_colors(&cx.theme().colors.terminal);
        let made = self.daemon.create_terminal(place, colors, cx);
        let own = key.clone();
        let task = cx.spawn_in(window, async move |screens, cx| {
            let made = made.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.show_new(&own, made, window, cx);
            });
        });
        self.making.insert(key, Making::Asked(task));
        true
    }

    fn show_new(
        &mut self,
        key: &WorkspaceKey,
        made: Result<Option<Terminal>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Making::Asked(done)) = self.making.remove(key) {
            done.detach();
        }
        match made {
            Ok(Some(terminal)) => {
                let list = self.lists.entry(key.clone()).or_default();
                let id = terminal.id.clone();
                // The daemon may have told it already.
                if list.get(&id).is_none() {
                    list.terminals = list.terminals.iter().cloned().chain([terminal]).collect();
                }
                if let Some(tabs) = self.tabs.get_mut(key) {
                    tabs.go_to(Subject::Terminal(id));
                }
            }
            Ok(None) => {}
            Err(why) => {
                toast::show(Toast::error(why), cx);
            }
        }
        self.show(window, cx);
    }

    /// Asks the user before anything is lost.
    pub(crate) fn close_tabs(
        &mut self,
        closing: Closing,
        subject: &Subject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.selected.clone() else {
            return;
        };
        let row = self.tabs.get(&key).map(|tabs| tabs.open());
        let tabs = closing.of(row.unwrap_or_default(), subject);
        let Some(terminals) = closable(&tabs) else {
            return;
        };
        let is_one = closing == Closing::Itself;
        if is_one && !self.closing.insert(subject.clone()) {
            return;
        }
        self.show_closing(cx);
        let (title, text) = closing.question(terminals.len());
        let answer = question::ask(Question::new(title, text, "Close"), window, cx);
        let subject = subject.clone();
        cx.spawn_in(window, async move |screens, cx| {
            let is_yes = answer.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                if is_one {
                    screens.closing.remove(&subject);
                    screens.show_closing(cx);
                }
                if is_yes {
                    screens.close_terminals(&key, terminals, is_one);
                    screens.show(window, cx);
                }
            });
        })
        .detach();
    }

    fn show_closing(&self, cx: &mut Context<Self>) {
        let closing: BTreeSet<_> = self.closing.clone();
        self.row.update(cx, |row, cx| row.close_soon(closing, cx));
    }

    /// Their tabs go at once, whatever the daemon says later.
    fn close_terminals(&mut self, key: &WorkspaceKey, terminals: Vec<String>, is_one: bool) {
        if let Some(List { terminals: all, .. }) = self.lists.get_mut(key) {
            let stays = |terminal: &&Terminal| !terminals.contains(&terminal.id);
            *all = all.iter().filter(stays).cloned().collect();
        }
        if let Some(tabs) = self.tabs.get_mut(key) {
            let closed: Vec<_> = terminals.iter().cloned().map(Subject::Terminal).collect();
            tabs.close(&closed);
        }
        match &*terminals {
            [terminal] if is_one => self.daemon.close_terminal(terminal),
            _ => self.daemon.close_terminals(terminals),
        }
    }

    pub(crate) fn rename_terminal(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.selected.as_ref().and_then(|key| self.lists.get(key));
        let terminal = list.and_then(|list| list.get(id)).cloned();
        let now = terminal.map(|terminal| terminal.title.unwrap_or(terminal.name));
        let (daemon, own) = (self.daemon.clone(), id.to_owned());
        let save = Box::new(move |title: String, cx: &mut App| {
            daemon.rename_terminal(&own, title.trim(), cx)
        });
        let name = names::rename_terminal(id);
        let rename = cx.new(|cx| {
            let (title, now) = ("Rename terminal", now.unwrap_or_default());
            Rename::new(name.clone(), title, now, MOST_LETTERS, save, window, cx)
        });
        // Without the shell there is nothing left to show it in.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.open_sheet(name, rename, window, cx));
    }
}

pub(crate) fn copy_id(subject: &Subject, cx: &mut App) {
    let (id, what) = match subject {
        Subject::Agent(id) => (id, "Agent ID"),
        Subject::Terminal(id) => (id, "Terminal ID"),
    };
    cx.write_to_clipboard(ClipboardItem::new_string(id.clone()));
    toast::show(Toast::copied(Some(what)), cx);
}
