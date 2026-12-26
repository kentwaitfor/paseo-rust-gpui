//! Adding a project: the sheet for it, and what it needs of a daemon.

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{Context, Entity, PathPromptOptions, WeakEntity, Window};
use paseo_protocol::WorkspaceProjectDescriptorPayload;
use paseo_ui::shell::{Asked, Shell};
use paseo_workspaces::HostId;
use paseo_workspaces::adding::{Answer as Found, Attempt, Repository, Target, Wish};
use paseo_workspaces_view::{AddProject, AddProjectEvent, Home, ListView, names};

use crate::daemon::{Answer, Told};
use crate::page_host::machine_of;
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
            | Asked::Diagnostics
            | Asked::DaemonSettings
            | Asked::TerminalProfiles
            | Asked::Usage => {}
        }
    }

    fn homes(&self) -> Vec<Home> {
        let all = self.hosts.nearest_first().into_iter();
        let homes = all.map(|(id, own)| {
            let told = &own.told;
            Home {
                target: Target {
                    id: id.clone(),
                    name: told.name.clone().unwrap_or_else(|| id.0.clone()),
                    is_online: told.is_connected,
                    can: told.projects,
                },
                machine: machine_of(id, told),
                projects: project_folders(told),
                last_location: self.projects.locations.get(id).cloned(),
            }
        });
        homes.collect()
    }

    /// The button for it can be in the shell, and the menu is in the list.
    pub(crate) fn follow_display(&mut self, list: Entity<ListView>, cx: &mut Context<Self>) {
        let is_open = list.read(cx).is_display_open(cx);
        // Without the shell nobody sees it.
        let _ = (self.shell).update(cx, |shell, cx| shell.show_display_open(is_open, cx));
    }

    /// For the first daemon that is there, unless the user comes from the page for a new workspace,
    /// which has one.
    pub(crate) fn ask_for_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_for_project_on(None, window, cx);
    }

    pub(crate) fn ask_for_project_on(
        &mut self,
        host: Option<&HostId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sheet().is_some() {
            return;
        }
        let homes = self.homes();
        let sheet = cx.new(|cx| AddProject::new(homes, host, window, cx));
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
            let homes = self.homes();
            sheet.update(cx, |sheet, cx| sheet.follow(homes, window, cx));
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
                let Some(daemon) = self.hosts.daemon(&question.host) else {
                    return;
                };
                let answer = daemon.find_folders(&question.text);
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
                let Some(daemon) = self.hosts.daemon(&question.host) else {
                    return;
                };
                let answer = daemon.find_repositories(&question.text);
                cx.spawn_in(window, async move |_, cx| {
                    let answer = found(answer.await);
                    let _ = sheet.update_in(cx, |sheet, window, cx| {
                        sheet.show_repositories(question, answer, window, cx);
                    });
                })
                .detach();
            }
            AddProjectEvent::Submit(host, attempt, wish) => {
                self.add(host, sheet, (attempt, wish), window, cx);
            }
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
        host: HostId,
        sheet: WeakEntity<AddProject>,
        (attempt, wish): (Attempt, Wish),
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some(daemon) = self.hosts.daemon(&host) else {
            return;
        };
        let added = daemon.add_project(&wish);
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
                    if let Some(location) = location {
                        screens.projects.locations.insert(host.clone(), location);
                    }
                    screens.new_workspace_in_added(&host, &project, window, cx);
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

fn project_folders(told: &Told) -> Vec<String> {
    let workspaces = told.directory.workspaces.iter();
    let folders = workspaces.filter_map(|workspace| workspace.project_root_path.clone());
    folders.filter(|folder| !folder.is_empty()).collect()
}

fn found<T>(answer: Result<Matches<T>, paseo_client::Failure>) -> Found<T> {
    match answer {
        Ok(matches) => Found::Found(matches.found, matches.problem),
        Err(_) => Found::Failed,
    }
}
