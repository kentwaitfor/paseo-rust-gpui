//! Adding a project: the sheet for it, and what it needs of a daemon.

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{Context, Entity, PathPromptOptions, WeakEntity, Window};
use paseo_protocol::WorkspaceProjectDescriptorPayload;
use paseo_ui::shell::{Asked, Shell};
use paseo_workspaces::HostId;
use paseo_workspaces::adding::{Adding, Answer as Found, Attempt, Repository, Target, Wish};
use paseo_workspaces_view::{AddProject, AddProjectEvent, ListView, names};

use crate::daemon::Answer;
use crate::screens::Screens;

/// What a search found, and what went wrong with it. There can be both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matches<T> {
    pub found: Vec<T>,
    pub problem: Option<String>,
}

/// What a daemon does for new projects.
pub trait AddsProjects {
    fn find_folders(&self, text: &str) -> Answer<Matches<String>>;
    fn find_repositories(&self, text: &str) -> Answer<Matches<Repository>>;
    /// Adds a project, which then is in the directory. The error is why it did not work, if that is
    /// known, for the user to read.
    fn add_project(&self, wish: &Wish) -> Added;
}

/// What came of adding a project.
pub type Added = std::pin::Pin<
    Box<dyn Future<Output = Result<WorkspaceProjectDescriptorPayload, Option<String>>>>,
>;

#[derive(Default)]
pub(crate) struct Projects {
    /// While it is open.
    sheet: Option<WeakEntity<AddProject>>,
    /// Where the last new project went, for each daemon.
    locations: BTreeMap<HostId, String>,
}

impl Screens {
    pub(crate) fn hear_shell(
        &mut self,
        _: &Entity<Shell>,
        asked: &Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match asked {
            Asked::AddProject => self.ask_for_project(window, cx),
            Asked::NewWorkspace => self.new_workspace(window, cx),
            Asked::ArchiveWorkspace => {
                if self.is_selecting(window, cx) {
                    self.archive_selected(window, cx);
                } else if let Some(key) = self.selected.clone() {
                    self.archive(&key, window, cx);
                }
            }
            Asked::UndoArchive => self.undo_last_archive(cx),
            Asked::DisplayPreferences => {
                self.list
                    .update(cx, |list, cx| list.toggle_display(window, cx));
            }
            // The app hears these.
            Asked::DirectConnection
            | Asked::RemoteSsh
            | Asked::PairingLink
            | Asked::OpenSettings
            | Asked::AgentProfiles
            | Asked::ToggleSettings
            | Asked::Diagnostics => {}
        }
    }

    fn target(&self) -> Option<Target> {
        let id = self.host()?;
        let name = self.told.name.clone().unwrap_or_else(|| id.0.clone());
        Some(Target {
            id,
            name,
            is_online: self.told.is_connected,
            can: self.told.projects,
        })
    }

    /// The button for it can be in the shell, and the menu is in the list.
    pub(crate) fn follow_display(&mut self, list: Entity<ListView>, cx: &mut Context<Self>) {
        let is_open = list.read(cx).is_display_open(cx);
        // Without the shell nobody sees it.
        let _ = (self.shell).update(cx, |shell, cx| shell.show_display_open(is_open, cx));
    }

    fn project_folders(&self) -> Vec<String> {
        let workspaces = self.told.directory.workspaces.iter();
        let folders = workspaces.filter_map(|workspace| workspace.project_root_path.clone());
        folders.filter(|folder| !folder.is_empty()).collect()
    }

    pub(crate) fn ask_for_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet().is_some() {
            return;
        }
        let targets = self.target().into_iter().collect();
        let last = self.host();
        let last = last.and_then(|host| self.projects.locations.get(&host).cloned());
        let folders = self.project_folders();
        let sheet = cx.new(|cx| {
            let adding = Adding::new(targets, None);
            AddProject::new(adding, folders, last, window, cx)
        });
        cx.subscribe_in(&sheet, window, Self::hear_sheet).detach();
        self.projects.sheet = Some(sheet.downgrade());
        // Without the shell nobody can add anything.
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::ADDING, sheet, window, cx);
        });
    }

    fn sheet(&self) -> Option<Entity<AddProject>> {
        self.projects.sheet.as_ref()?.upgrade()
    }

    /// Tells an open sheet what is new.
    pub(crate) fn follow_sheet(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sheet) = self.sheet() {
            let targets = self.target().into_iter().collect();
            let folders = self.project_folders();
            sheet.update(cx, |sheet, cx| sheet.follow(targets, folders, window, cx));
        }
    }

    fn hear_sheet(
        &mut self,
        sheet: &Entity<AddProject>,
        event: &AddProjectEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sheet = sheet.downgrade();
        match event.clone() {
            AddProjectEvent::FindFolders(asks, question) => {
                let answer = self.daemon.find_folders(&question.text);
                cx.spawn_in(window, async move |_, cx| {
                    let answer = found(answer.await);
                    // The sheet may be closed by then.
                    let _ = sheet.update_in(cx, |sheet, window, cx| {
                        sheet.show_folders(asks, question, answer, window, cx);
                    });
                })
                .detach();
            }
            AddProjectEvent::FindRepositories(question) => {
                let answer = self.daemon.find_repositories(&question.text);
                cx.spawn_in(window, async move |_, cx| {
                    let answer = found(answer.await);
                    let _ = sheet.update_in(cx, |sheet, window, cx| {
                        sheet.show_repositories(question, answer, window, cx);
                    });
                })
                .detach();
            }
            AddProjectEvent::Submit(attempt, wish) => self.add(sheet, attempt, wish, window, cx),
            AddProjectEvent::Browse => Self::browse(sheet, window, cx),
            AddProjectEvent::AddHost => {
                let _ = self
                    .shell
                    .update(cx, |_, cx| cx.emit(Asked::DirectConnection));
            }
        }
    }

    fn add(
        &self,
        sheet: WeakEntity<AddProject>,
        attempt: Attempt,
        wish: Wish,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let (host, added) = (self.host(), self.daemon.add_project(&wish));
        cx.spawn_in(window, async move |screens, cx| {
            let project = match added.await {
                Ok(project) => project,
                Err(why) => {
                    let why = why.unwrap_or_else(|| wish.failed().into());
                    // The sheet may be closed by then.
                    let _ = sheet.update_in(cx, |sheet, window, cx| {
                        sheet.fail(attempt, why, window, cx);
                    });
                    return;
                }
            };
            // Who closed the sheet doesn't wait for the project any more.
            let is_awaited = sheet.update(cx, |sheet, cx| sheet.succeed(attempt, cx));
            if is_awaited.unwrap_or(false) {
                let _ = screens.update_in(cx, |screens, window, cx| {
                    let location = wish.location().map(str::to_owned);
                    if let Some((host, location)) = host.zip(location) {
                        screens.projects.locations.insert(host, location);
                    }
                    screens.new_workspace_in_added(&project, window, cx);
                });
            }
        })
        .detach();
    }

    /// Lets the user choose a folder in the system's own window.
    fn browse(sheet: WeakEntity<AddProject>, window: &Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |_, cx| {
            let folder = match chosen.await {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| {
                    let folder = paths.into_iter().next()?;
                    folder.into_os_string().into_string().ok()
                })),
                Ok(Err(_)) | Err(_) => Err(()),
            };
            let _ = sheet.update_in(cx, |sheet, window, cx| sheet.browsed(folder, window, cx));
        })
        .detach();
    }
}

fn found<T>(answer: Result<Matches<T>, paseo_client::Failure>) -> Found<T> {
    match answer {
        Ok(matches) => Found::Found(matches.found, matches.problem),
        Err(_) => Found::Failed,
    }
}
