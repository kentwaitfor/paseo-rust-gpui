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
    /// It is asked for once the daemon is there. Without a launch, it gets the user's shell.
    Waits(Option<Launch>, Goal),
    Asked(Task<()>),
}

/// Where the tab of a new terminal comes.
#[derive(Debug, Clone)]
pub(crate) enum Goal {
    /// The pane with the focus.
    Here,
    /// The one where the user wanted it, or that with the focus if it is gone.
    In(PaneId),
    /// It takes over this tab.
    For(Subject),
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
            around: self.surroundings(cx),
            profiles: self.told().profiles.iter().map(offered).collect(),
            is_making_terminal: making.is_some(),
            archived: self.archived_here(),
        };
        self.offer_on_phones(&new, cx);
        for (_, row) in self.paned.rows() {
            row.update(cx, |row, cx| row.offer(new.clone(), cx));
        }
        self.switcher
            .update(cx, |view, cx| view.can_make_terminal(making.is_none(), cx));
    }

    /// The daemon may have lost it since the user saw it.
    pub(crate) fn launch_of(&self, profile: &str) -> Option<Launch> {
        let mut profiles = self.told().profiles.iter();
        let profile = profiles.find(|own| own.id == profile)?;
        Some(profile.launch())
    }

    /// In the pane with the focus.
    pub(crate) fn new_terminal(
        &mut self,
        launch: Option<Launch>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = self.open_tabs().map(|tabs| tabs.paned().panes().focused());
        let goal = pane.map_or(Goal::Here, |pane| Goal::In(pane.clone()));
        self.new_terminal_for(goal, launch, window, cx);
    }

    /// Only one at a time for each workspace.
    pub(crate) fn new_terminal_for(
        &mut self,
        goal: Goal,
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
        self.making.insert(key, Making::Waits(launch, goal));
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
        let Some(Making::Waits(launch, goal)) = self.making.get(&key) else {
            return false;
        };
        let (launch, goal) = (launch.clone(), goal.clone());
        let colors = default_colors(&cx.theme().colors.terminal);
        let Some(daemon) = self.hosts.daemon(&key.host) else {
            return false;
        };
        let made = daemon.create_terminal(place, launch, colors, cx);
        let own = key.clone();
        let task = cx.spawn_in(window, async move |screens, cx| {
            let made = made.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.show_new(&own, &goal, made, window, cx);
            });
        });
        self.making.insert(key, Making::Asked(task));
        true
    }

    fn show_new(
        &mut self,
        key: &WorkspaceKey,
        goal: &Goal,
        made: Result<Option<Terminal>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Making::Asked(done)) = self.making.remove(key) {
            done.detach();
        }
        match made {
            Ok(Some(terminal)) => {
                self.go_to_new_terminal(key, goal, terminal);
            }
            Ok(None) => {}
            Err(why) => {
                toast::show(Toast::error(why), cx);
            }
        }
        self.show(window, cx);
    }

    /// Its tab opens where the user wanted it.
    pub(crate) fn go_to_new_terminal(
        &mut self,
        key: &WorkspaceKey,
        goal: &Goal,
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
            match goal {
                Goal::Here => tabs.go_to(terminal),
                Goal::In(pane) => tabs.go_to_in(pane, &terminal),
                Goal::For(tab) => tabs.replace(tab, &terminal),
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
        Subject::Subagent(_)
        | Subject::Draft(_)
        | Subject::Setup(_)
        | Subject::View(_)
        | Subject::Browser(_)
        | Subject::New(_) => return,
        // What it has in place of one is its path.
        Subject::File(path) => (path, "Path"),
        Subject::Commit(sha) => (sha, "Commit"),
        // It has nothing like it.
        Subject::Changes(_) => return,
    };
    copy(id, what, cx);
}

pub(crate) fn copy(text: &str, what: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    toast::show(Toast::copied(Some(what)), cx);
}
