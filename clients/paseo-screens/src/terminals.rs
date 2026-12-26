//! What the user does with the tabs of terminals: opening and naming them.

use gpui::prelude::*;
use gpui::{
    App, ClipboardItem, Context, Entity, KeyBinding, NoAction, Task, WeakEntity, Window, actions,
};
use paseo_chat_view::ChatView;
use paseo_client::directory::Progress;
use paseo_client::terminals::{Place, Terminal};
use paseo_terminal::profiles::{Launch, Profile, Sign};
use paseo_ui::icon::Icon;
use paseo_ui::overlay;
use paseo_ui::provider_icon::ProviderIcon;
use paseo_ui::rename::Rename;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{Subject, WorkspaceKey};
use paseo_workspaces_view::{NewTabs, TerminalProfile};

use crate::names;
use crate::screens::Screens;
use crate::terminal::{TerminalPane, default_colors};

actions!(
    workspace,
    [
        NewAgent,
        NewTerminal,
        NewWorkspace,
        CloseTab,
        ReopenTab,
        Find
    ]
);

/// Of the title of a terminal.
const MOST_LETTERS: usize = 200;

/// Sets up the keys that work everywhere in the app.
pub fn init(cx: &mut App) {
    // The first is how it is written, and the second what some systems tell.
    let new = |keys| KeyBinding::new(keys, NewTerminal, None);
    cx.bind_keys(["ctrl-shift-`", "ctrl-~"].map(new));
    let is_mac = *cx.global::<Keyboard>() == Keyboard::Mac;
    let agent = if is_mac {
        "cmd-shift-a"
    } else {
        "ctrl-shift-a"
    };
    // A browser keeps the usual keys for its own tabs.
    let (close, reopen) = match (cfg!(target_family = "wasm"), is_mac) {
        (true, _) => ("alt-shift-w", "alt-shift-t"),
        (false, true) => ("cmd-w", "cmd-shift-t"),
        (false, false) => ("ctrl-w", "ctrl-shift-t"),
    };
    let find = if is_mac { "cmd-f" } else { "ctrl-f" };
    let workspace = if is_mac { "cmd-n" } else { "ctrl-n" };
    cx.bind_keys([
        KeyBinding::new(find, Find, None),
        KeyBinding::new(close, CloseTab, None),
        KeyBinding::new(reopen, ReopenTab, None),
        KeyBinding::new(agent, NewAgent, None),
        KeyBinding::new(workspace, NewWorkspace, None),
    ]);
    // The program in a terminal needs these.
    let for_program = |keys| KeyBinding::new(keys, NoAction, Some("Terminal"));
    cx.bind_keys(
        [
            "ctrl-b",
            "ctrl-n",
            "ctrl-w",
            "ctrl-shift-a",
            "ctrl-shift-t",
            "tab",
            "shift-tab",
        ]
        .map(for_program),
    );
}

/// A terminal that the user wants in a workspace.
pub(crate) enum Making {
    /// It is asked for once the daemon is there. Without a launch, it gets the user's shell.
    Waits(Option<Launch>),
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
        hear::<NewAgent>(Self::new_agent, window, cx);
        hear::<NewTerminal>(
            |screens, window, cx| screens.new_terminal(None, window, cx),
            window,
            cx,
        );
        hear::<NewWorkspace>(Self::press_new_workspace, window, cx);
        hear::<CloseTab>(Self::close_shown, window, cx);
        hear::<ReopenTab>(Self::reopen_last, window, cx);
        let (window, screens) = (window.window_handle(), cx.weak_entity());
        App::on_action(cx, move |_: &Find, cx| {
            let shown =
                |screens: &Screens, _: &App| (screens.shown_chat(), screens.shown_terminal());
            let (chat, pane) = screens.read_with(cx, shown).unwrap_or_default();
            if overlay::is_open(cx) || chat.is_none() && pane.is_none() {
                // Something else may have a use for the key.
                cx.propagate();
                return;
            }
            // The window is busy with the key.
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    if let Some(chat) = chat {
                        chat.update(cx, |chat, cx| chat.find(window, cx));
                    } else if let Some(pane) = pane {
                        pane.update(cx, |pane, cx| pane.open_search(window, cx));
                    }
                });
            });
        });
    }

    fn shown_chat(&self) -> Option<Entity<ChatView>> {
        let chat = match self.shown_subagent() {
            Some(key) => self.subagents.chats.get(&key),
            None => self.chats.get(&self.shown_agent()?),
        };
        chat.cloned()
    }

    fn shown_terminal(&self) -> Option<Entity<TerminalPane>> {
        match self.shown_tab()? {
            Subject::Terminal(id) => self.terminals.get(id).cloned(),
            _ => None,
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

    pub(crate) fn offer_new_tabs(&self, cx: &mut Context<Self>) {
        let making = self.selected.as_ref().and_then(|key| self.making.get(key));
        let new = NewTabs {
            profiles: self.told.profiles.iter().map(offered).collect(),
            is_making_terminal: making.is_some(),
        };
        self.row.update(cx, |row, cx| row.offer(new, cx));
    }

    pub(crate) fn start_profile(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut profiles = self.told.profiles.iter();
        // The daemon may have lost it since the menu opened.
        if let Some(profile) = profiles.find(|profile| profile.id == id) {
            let launch = profile.launch();
            self.new_terminal(Some(launch), window, cx);
        }
    }

    /// Only one at a time for each workspace.
    pub(crate) fn new_terminal(
        &mut self,
        launch: Option<Launch>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        self.making.insert(key, Making::Waits(launch));
        if !self.make_terminal(window, cx) {
            let text = "Preparing workspace, opening terminal when ready...";
            toast::show(Toast::new(text), cx);
        }
        self.offer_new_tabs(cx);
    }

    /// Asks for the terminal that the open workspace waits for. False if it has to go on waiting.
    pub(crate) fn make_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(key) = self.selected.clone() else {
            return false;
        };
        let Some(place) = self.place().filter(|_| self.told.is_connected) else {
            return false;
        };
        let Some(Making::Waits(launch)) = self.making.get(&key) else {
            return false;
        };
        let launch = launch.clone();
        let colors = default_colors(&cx.theme().colors.terminal);
        let made = self.daemon.create_terminal(place, launch, colors, cx);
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

fn offered(profile: &Profile) -> TerminalProfile {
    TerminalProfile {
        id: profile.id.clone(),
        name: profile.name.clone(),
        icon: match profile.sign() {
            Sign::Chosen(provider) => Some(Icon::of_provider(&provider)),
            Sign::Guessed(provider) => ProviderIcon::named(&provider).map(Icon::Provider),
            Sign::None => None,
        },
    }
}

pub(crate) fn copy_id(subject: &Subject, cx: &mut App) {
    let (id, what) = match subject {
        Subject::Agent(id) => (id, "Agent ID"),
        Subject::Terminal(id) => (id, "Terminal ID"),
        // Their menus do not offer that.
        Subject::Subagent(_) | Subject::Draft(_) => return,
        // What it has in place of one is its path.
        Subject::File(path) => (path, "Path"),
        Subject::Commit(sha) => (sha, "Commit"),
        // It has nothing like it.
        Subject::Changes => return,
    };
    copy(id, what, cx);
}

pub(crate) fn copy(text: &str, what: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    toast::show(Toast::copied(Some(what)), cx);
}
