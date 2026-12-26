//! What the user does with the tabs of terminals: opening and naming them.

use gpui::prelude::*;
use gpui::{App, ClipboardItem, Context, KeyBinding, NoAction, Task, Window};
use paseo_client::directory::Progress;
use paseo_client::terminals::{Place, Terminal};
use paseo_terminal::profiles::{Launch, Profile, Sign};
use paseo_ui::icon::Icon;
use paseo_ui::provider_icon::ProviderIcon;
use paseo_ui::rename::Rename;
use paseo_ui::shortcuts::TERMINAL;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{PaneId, Subject, TerminalId, WorkspaceKey};
use paseo_workspaces_view::{NewTabs, TerminalProfile};

use crate::screens::Screens;
use crate::terminal::default_colors;
use crate::{finding, names};

/// Of the title of a terminal.
pub(crate) const MOST_LETTERS: usize = 200;

/// Sets up the keys that are none of the app's shortcuts.
pub fn init(cx: &mut App) {
    // Elsewhere they move the focus.
    let for_program = |keys| KeyBinding::new(keys, NoAction, Some(TERMINAL));
    cx.bind_keys(["tab", "shift-tab"].map(for_program));
    finding::init(cx);
}

/// A terminal that the user wants in a workspace.
pub(crate) enum Making {
    /// It is asked for once the daemon is there. Without a launch, it gets the user's shell. Its tab
    /// comes in the pane where the user wanted it.
    Waits(Option<Launch>, Option<PaneId>),
    Asked(Task<()>),
}

impl Screens {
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
            profiles: self.told().profiles.iter().map(offered).collect(),
            is_making_terminal: making.is_some(),
        };
        for (_, row) in self.paned.rows() {
            row.update(cx, |row, cx| row.offer(new.clone(), cx));
        }
    }

    pub(crate) fn start_profile(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut profiles = self.told().profiles.iter();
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
            && self.told().directory.workspaces_progress == Progress::Ready;
        if is_known && self.place().is_none() {
            toast::show(Toast::error("Workspace path is not available yet"), cx);
            return;
        }
        let pane = self.tabs.get(&key);
        let pane = pane.map(|tabs| tabs.paned().panes().focused().clone());
        self.making.insert(key, Making::Waits(launch, pane));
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
        let Some(place) = self.place().filter(|_| self.told().is_connected) else {
            return false;
        };
        let Some(Making::Waits(launch, pane)) = self.making.get(&key) else {
            return false;
        };
        let (launch, pane) = (launch.clone(), pane.clone());
        let colors = default_colors(&cx.theme().colors.terminal);
        let Some(daemon) = self.hosts.daemon(&key.host) else {
            return false;
        };
        let made = daemon.create_terminal(place, launch, colors, cx);
        let own = key.clone();
        let task = cx.spawn_in(window, async move |screens, cx| {
            let made = made.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.show_new(&own, pane.as_ref(), made, window, cx);
            });
        });
        self.making.insert(key, Making::Asked(task));
        true
    }

    fn show_new(
        &mut self,
        key: &WorkspaceKey,
        pane: Option<&PaneId>,
        made: Result<Option<Terminal>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Making::Asked(done)) = self.making.remove(key) {
            done.detach();
        }
        match made {
            Ok(Some(terminal)) => {
                self.go_to_new_terminal(key, pane, terminal);
            }
            Ok(None) => {}
            Err(why) => {
                toast::show(Toast::error(why), cx);
            }
        }
        self.show(window, cx);
    }

    /// In the pane with the focus if `pane` is not there.
    pub(crate) fn go_to_new_terminal(
        &mut self,
        key: &WorkspaceKey,
        pane: Option<&PaneId>,
        terminal: Terminal,
    ) {
        let list = self.lists.entry(key.clone()).or_default();
        let id = terminal.id.clone();
        // The daemon may have told it already.
        if list.get(&id).is_none() {
            list.terminals = list.terminals.iter().cloned().chain([terminal]).collect();
        }
        if let Some(tabs) = self.tabs.get_mut(key) {
            let terminal = Subject::Terminal(id);
            match pane {
                Some(pane) => tabs.go_to_in(pane, &terminal),
                None => tabs.go_to(terminal),
            }
        }
    }

    pub(crate) fn rename_terminal(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.selected.as_ref().and_then(|key| self.lists.get(key));
        let terminal = list.and_then(|list| list.get(id)).cloned();
        let now = terminal.map(|terminal| terminal.title.unwrap_or(terminal.name));
        let Some(daemon) = self.daemon_here().cloned() else {
            return;
        };
        let own = TerminalId::new(id);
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
        icon: icon_of(profile),
    }
}

pub(crate) fn icon_of(profile: &Profile) -> Option<Icon> {
    match profile.sign() {
        Sign::Chosen(provider) => Some(Icon::of_provider(&provider)),
        Sign::Guessed(provider) => ProviderIcon::named(&provider).map(Icon::Provider),
        Sign::None => None,
    }
}

pub(crate) fn copy_id(subject: &Subject, cx: &mut App) {
    let (id, what) = match subject {
        Subject::Agent(id) => (id, "Agent ID"),
        Subject::Terminal(id) => (id, "Terminal ID"),
        // Their menus do not offer that.
        Subject::Subagent(_) | Subject::Draft(_) | Subject::Setup(_) => return,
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
