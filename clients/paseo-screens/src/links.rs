//! Files and folders that a text mentions, and how they open. All kinds of texts come here.

use std::collections::HashMap;

use gpui::{App, Context, Entity, Task, Window};
use paseo_chat_view::{ChatEvent, ChatView};
use paseo_client::files::ReadFile;
use paseo_content::links::Place;
use paseo_content::links::{
    FileTarget, Mentioned, Search, full_path, is_absolute, is_same_folder, mentioned, relative_path,
};
use paseo_ui::leaving;
use paseo_ui::shell::{Asked, SettingsWanted};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{AgentId, AgentKey, FileSpot, HostId, OpensIn, Subject, Wish, WorkspaceKey};

use crate::file::{FilePane, FromFile};
use crate::link_menu::PressedLink;
use crate::screens::Screens;
use crate::terminal::{OpenPath, TerminalPane};

/// Where somebody pressed a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Text {
    /// Agents often leave out the first folder of a path. Such a file is looked for.
    Chat,
    File,
    /// Each press opens something here, also if the one before is still on its way.
    Terminal {
        is_beside: bool,
    },
}

/// A text with links.
#[derive(Debug, Clone)]
pub(crate) struct Around {
    pub(crate) text: Text,
    /// The paths in it start here.
    pub(crate) folder: Option<String>,
}

impl Around {
    pub(crate) fn chat(view: &Entity<ChatView>, cx: &App) -> Self {
        Self {
            text: Text::Chat,
            folder: view.read(cx).folder().map(String::from),
        }
    }

    pub(crate) fn folder(&self) -> Option<&str> {
        let folder = self.folder.as_deref().map(str::trim);
        folder.filter(|folder| !folder.is_empty())
    }
}

/// The user went elsewhere if this is another one.
type Spot = (Option<WorkspaceKey>, Option<Subject>);

#[derive(Default)]
pub(crate) struct Links {
    /// Where files are, by their daemon, the folder and the end of the path that was written.
    found: HashMap<(Option<HostId>, String, String), String>,
    /// The last one that was pressed.
    opening: Option<Task<()>>,
}

/// What a path turned out to lead to.
pub(crate) enum Goal {
    File(FileTarget),
    Folder(String),
}

impl Screens {
    fn spot(&self) -> Spot {
        let front = self.front_key().map(|tab| tab.subject);
        (self.selected.clone(), front)
    }

    /// Finds a file by the end of its path, and tells its path from the folder on. The daemon is asked until it has
    /// found it once.
    pub(crate) fn find_file(
        &mut self,
        search: &Search,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> Task<Option<String>> {
        let Some(folder) = around.folder() else {
            return Task::ready(None);
        };
        let key = (self.host(), folder.to_owned(), search.ending.clone());
        if let Some(found) = self.links.found.get(&key) {
            return Task::ready(Some(found.clone()));
        }
        let Some(daemon) = self.daemon_here() else {
            return Task::ready(None);
        };
        let answer = daemon.find_file(folder, &search.ending);
        cx.spawn(async move |screens, cx| {
            let path = answer.await.ok().flatten()?;
            let _ = screens.update(cx, |screens, _| {
                screens.links.found.insert(key, path.clone());
            });
            Some(path)
        })
    }

    /// Opens a file that the daemon has to look for.
    pub(crate) fn open_found(&mut self, search: Search, around: Around, cx: &mut Context<Self>) {
        self.open_found_in(None, search, around, cx);
    }

    /// Opens it in this place, or where the user wants files of such a text.
    pub(crate) fn open_found_in(
        &mut self,
        place: Option<OpensIn>,
        search: Search,
        around: Around,
        cx: &mut Context<Self>,
    ) {
        let (path, from) = (self.find_file(&search, &around, cx), self.spot());
        cx.spawn(async move |screens, cx| {
            let path = path.await;
            let _ = screens.update(cx, |screens, cx| {
                if screens.spot() != from {
                    return;
                }
                match path.zip(around.folder()) {
                    Some((path, folder)) => {
                        let file = search.found(folder, &path);
                        screens.open_mentioned_in(place, file, around, cx);
                    }
                    None => {
                        let text = format!("No file found for {}", search.target.raw.trim());
                        toast::show(Toast::error(text), cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Opens a file in its tab, at its line, or a folder. Only the daemon can tell which of both it is.
    pub(crate) fn open_mentioned(
        &mut self,
        file: FileTarget,
        around: Around,
        cx: &mut Context<Self>,
    ) {
        self.open_mentioned_in(None, file, around, cx);
    }

    /// Opens it in this place, or where the user wants files of such a text.
    pub(crate) fn open_mentioned_in(
        &mut self,
        place: Option<OpensIn>,
        file: FileTarget,
        around: Around,
        cx: &mut Context<Self>,
    ) {
        let goal = self.goal(file, &around, cx);
        let (from, text) = (self.spot(), around.text);
        let opening = cx.spawn(async move |screens, cx| {
            let Some(goal) = goal.await else {
                return;
            };
            let _ = screens.update(cx, |screens, cx| {
                if screens.spot() == from {
                    screens.go_to_goal(goal, place, &around, cx);
                }
            });
        });
        match text {
            Text::Terminal { .. } => opening.detach(),
            Text::Chat | Text::File => self.links.opening = Some(opening),
        }
    }

    pub(crate) fn goal(
        &self,
        file: FileTarget,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> Task<Option<Goal>> {
        let folder = around.folder();
        let path = match mentioned(&file.path, folder) {
            None => return Task::ready(None),
            Some(Mentioned::Folder(path)) => return Task::ready(Some(Goal::Folder(path))),
            Some(Mentioned::File(path)) => path,
        };
        // Folders have no lines.
        let asked = match file.lines.start {
            None if folder.is_some() => ReadFile::named(&path, folder),
            _ => None,
        };
        let moved = match around.text {
            Text::Chat => Search::moved(&file, folder),
            Text::File | Text::Terminal { .. } => None,
        };
        let moved = moved.zip(folder.map(String::from));
        let daemon = self.daemon_here().cloned();
        cx.spawn(async move |_, _| {
            let Some(daemon) = daemon else {
                return Some(Goal::File(file));
            };
            if let Some(asked) = asked
                && daemon
                    .list_folder(&asked.workspace, &asked.path)
                    .await
                    .is_ok()
            {
                return Some(Goal::Folder(path));
            }
            if let Some((search, folder)) = moved
                && let Ok(Some(found)) = daemon.find_file(&folder, &search.ending).await
            {
                return Some(Goal::File(search.found(&folder, &found)));
            }
            Some(Goal::File(file))
        })
    }

    fn go_to_goal(
        &mut self,
        goal: Goal,
        place: Option<OpensIn>,
        around: &Around,
        cx: &mut Context<Self>,
    ) {
        let file = match goal {
            Goal::File(file) => file,
            Goal::Folder(path) => return self.show_folder(&path, around.folder(), cx),
        };
        let path = match (around.text, mentioned(&file.path, around.folder())) {
            // As in the original, a file can have two tabs because of this.
            (Text::Terminal { .. }, _) => file.path,
            (_, Some(Mentioned::File(path))) => path,
            (_, Some(Mentioned::Folder(_)) | None) => return,
        };
        let spot = FileSpot::new(&path, file.lines.start, file.lines.end);
        if let Some((spot, key)) = spot.zip(self.selected.clone()) {
            let from = self.front_key().map(|tab| tab.subject);
            let is_beside = around.text == Text::Terminal { is_beside: true };
            if (is_beside || place == Some(OpensIn::Side)) && self.has_panes() {
                return self.open_at_side(&Wish::File(spot), from.as_ref(), cx);
            }
            let place = match around.text {
                Text::Terminal { .. } => OpensIn::Main,
                Text::Chat | Text::File => self.opens_in(|beside| beside.chat_files),
            };
            self.open_file(key, spot, (place, from.as_ref()), cx);
        }
    }

    /// Shows a folder of the workspace beside it, and any other in the program of the system for that.
    fn show_folder(&mut self, path: &str, start: Option<&str>, cx: &mut Context<Self>) {
        let path = start.map_or_else(|| path.to_owned(), |start| full_path(path, start));
        let inside = match self.folder() {
            Some(own) if is_same_folder(&path, own) => Some(".".to_owned()),
            Some(own) => relative_path(&path, own),
            None => (!is_absolute(&path)).then(|| path.clone()),
        };
        match inside {
            Some(inside) => self.explore(&inside, cx),
            None => self.open_outer_folder(&path, cx),
        }
    }

    /// What a chat wants with the files that its texts mention.
    pub(crate) fn hear_links(
        &mut self,
        view: &Entity<ChatView>,
        event: &ChatEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let around = Around::chat(view, cx);
        match event {
            ChatEvent::OpenFile(file) => self.open_mentioned(file.clone(), around, cx),
            ChatEvent::OpenFound(search) => self.open_found(search.clone(), around, cx),
            ChatEvent::LinkMenu { lead, url, at } => {
                let pressed = PressedLink {
                    lead: lead.clone(),
                    url: url.clone(),
                    at: *at,
                };
                self.open_link_menu(&pressed, around, window, cx);
            }
            ChatEvent::LookUp(search) => {
                let path = self.find_file(search, &around, cx);
                let (view, search) = (view.downgrade(), search.clone());
                cx.spawn(async move |_, cx| {
                    if let Some(path) = path.await {
                        // The chat may be closed by then.
                        let _ = view.update(cx, |view, cx| view.found_file(&search, path, cx));
                    }
                })
                .detach();
            }
            _ => {}
        }
    }

    /// What somebody wants with the links and pictures in a file.
    pub(crate) fn hear_file(
        &mut self,
        pane: &Entity<FilePane>,
        event: &FromFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let around = Around {
            text: Text::File,
            folder: self.folder().map(String::from),
        };
        match event {
            FromFile::Open(file) => self.open_mentioned(file.clone(), around, cx),
            FromFile::Find(search) => self.open_found(search.clone(), around, cx),
            FromFile::LookUp(search) => {
                let path = self.find_file(search, &around, cx);
                let (pane, search) = (pane.downgrade(), search.clone());
                cx.spawn(async move |_, cx| {
                    if let Some(path) = path.await {
                        // Its tab may be closed by then.
                        let _ = pane.update(cx, |pane, cx| pane.found_file(&search, path, cx));
                    }
                })
                .detach();
            }
            FromFile::Show(place) => self.show_place(place, window, cx),
            FromFile::Modified => self.show_soon(cx),
            FromFile::LinkMenu(link) => self.open_link_menu(link, around, window, cx),
            FromFile::Enlarge(picture) => self.enlarge(picture.clone().into(), window, cx),
        }
    }

    /// Asks before another app opens. A link can also lead to something here.
    pub(crate) fn follow_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(place) = leaving::open(url, cx) {
            self.show_place(&place, window, cx);
        }
    }

    /// Those that are not here yet lead nowhere.
    fn show_place(&mut self, place: &Place, window: &mut Window, cx: &mut Context<Self>) {
        match place {
            Place::Agent { server, agent } => {
                let agent = AgentKey::new(HostId(server.clone()), AgentId::new(&**agent));
                self.follow_agent(agent, window, cx);
            }
            Place::Workspace { server, workspace } => {
                let key = WorkspaceKey {
                    host: HostId(server.clone()),
                    id: workspace.clone(),
                };
                if !self.hosts.knows(&key.host) {
                    return self.go_to_first_host(window, cx);
                }
                self.visit(key, window, cx);
                self.show(window, cx);
            }
            // The original has no page for projects any more.
            Place::New | Place::OpenProject => self.new_workspace(window, cx),
            Place::Settings(page) => {
                // Without the shell there is nothing left to show them in.
                let _ = self.shell.update(cx, |_, cx| match page {
                    Some(page) => cx.emit(SettingsWanted(*page)),
                    None => cx.emit(Asked::OpenSettings),
                });
            }
            // Nor one for agents.
            Place::Sessions => self.go_to_last(None, window, cx),
            Place::Schedules => {}
        }
    }

    /// Somebody pressed a path in a terminal.
    pub(crate) fn hear_terminal(
        &mut self,
        _: Entity<TerminalPane>,
        OpenPath { file, is_beside }: &OpenPath,
        cx: &mut Context<Self>,
    ) {
        let around = Around {
            text: Text::Terminal {
                is_beside: *is_beside,
            },
            folder: self.folder().map(String::from),
        };
        self.open_mentioned(file.clone(), around, cx);
    }
}
