//! Importing a session: the sheet for it, and what it needs of a daemon.

use gpui::prelude::*;
use gpui::{Context, Entity, Window};
use paseo_client::providers::Catalog;
use paseo_workspaces::adding::Wish as NewProject;
use paseo_workspaces::importing::{self, Found, Provider, Question, Scope, Target, Wish};
use paseo_workspaces::{Subject, WorkspaceKey};
use paseo_workspaces_view::{ImportSession, ImportSessionEvent, names};

use crate::daemon::Answer;
use crate::screens::Screens;

/// The agent that goes on with a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    pub agent: String,
    pub folder: String,
    /// Older daemons do not say it.
    pub workspace: Option<String>,
}

/// What a daemon does with the sessions that its providers have.
pub trait ImportsSessions {
    fn list_sessions(&self, question: &Question) -> Answer<Found>;
    fn import_session(&self, wish: &Wish) -> Answer<Imported>;
    /// Tells [`Screens::follow_session_providers`] from now on which providers there are for agents
    /// in this folder, or in none. Without anything it stops.
    fn follow_session_providers(&self, folder: Option<Option<&str>>);
}

#[derive(Default)]
pub(crate) struct Sessions {
    /// It stays when it closes, with all that was listed.
    sheet: Option<Entity<ImportSession>>,
    /// An agent that opens as soon as its workspace is there.
    arriving: Option<(WorkspaceKey, String)>,
}

impl Screens {
    fn import_target(&self) -> Target {
        let id = self.host().map(|id| id.0).unwrap_or_default();
        Target {
            name: self.told.name.clone().unwrap_or(id),
            is_connected: self.told.is_connected,
            can: self.told.sessions,
        }
    }

    /// Opens the sheet. Without a scope, the agent goes to the workspace of the session's folder.
    pub(crate) fn ask_for_session(
        &mut self,
        scope: Option<Scope>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sheet = self.sessions.sheet.clone().unwrap_or_else(|| {
            let clock = self.clock.clone();
            let sheet = cx.new(|cx| ImportSession::new(move |cx| clock(cx), window, cx));
            cx.subscribe_in(&sheet, window, Self::hear_import).detach();
            self.sessions.sheet = Some(sheet.clone());
            sheet
        });
        self.follow_import(window, cx);
        sheet.update(cx, |sheet, cx| sheet.open(scope, window, cx));
        // Without the shell nobody can import anything.
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::IMPORTING, sheet, window, cx);
        });
    }

    /// Tells the sheet what is new.
    pub(crate) fn follow_import(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sheet) = &self.sessions.sheet {
            let target = self.import_target();
            let projects = importing::projects(&self.told.directory.workspaces);
            sheet.update(cx, |sheet, cx| sheet.follow(target, projects, window, cx));
        }
    }

    /// Takes over which providers there are for agents in this folder, or in none.
    pub fn follow_session_providers(
        &mut self,
        folder: Option<String>,
        catalog: &Catalog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let providers = catalog.iter().map(|provider| Provider {
            id: provider.provider.clone(),
            label: provider.label.clone(),
            is_enabled: provider.enabled.unwrap_or(true),
        });
        let providers = providers.collect();
        if let Some(sheet) = &self.sessions.sheet {
            sheet.update(cx, |sheet, cx| {
                sheet.show_providers(folder, providers, window, cx);
            });
        }
    }

    fn hear_import(
        &mut self,
        sheet: &Entity<ImportSession>,
        event: &ImportSessionEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.clone() {
            ImportSessionEvent::FollowProviders(folder) => {
                self.daemon
                    .follow_session_providers(Some(folder.as_deref()));
            }
            ImportSessionEvent::Closed => self.daemon.follow_session_providers(None),
            ImportSessionEvent::Ask(question, attempt) => {
                let answer = self.daemon.list_sessions(&question);
                let sheet = sheet.downgrade();
                cx.spawn_in(window, async move |_, cx| {
                    let answer = answer.await.map_err(|why| why.to_string());
                    let _ = sheet.update_in(cx, |sheet, window, cx| {
                        sheet.answer(&question, attempt, answer, window, cx);
                    });
                })
                .detach();
            }
            ImportSessionEvent::Import(wish) => self.import(sheet.clone(), wish, window, cx),
        }
    }

    fn import(
        &self,
        sheet: Entity<ImportSession>,
        wish: Wish,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let imported = self.daemon.import_session(&wish);
        let (daemon, sheet) = (self.daemon.clone(), sheet.downgrade());
        cx.spawn_in(window, async move |screens, cx| {
            let imported = match imported.await {
                Ok(imported) => imported,
                Err(_) => {
                    let _ = sheet.update_in(cx, |sheet, window, cx| sheet.fail(window, cx));
                    return;
                }
            };
            let _ = sheet.update_in(cx, |sheet, window, cx| sheet.succeed(window, cx));
            if wish.workspace.is_none() {
                // The project of its folder may not be here yet.
                let path = imported.folder.clone();
                if daemon
                    .add_project(&NewProject::Open { path })
                    .await
                    .is_err()
                {
                    return;
                }
            }
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.await_agent(imported, window, cx);
            });
        })
        .detach();
    }

    fn await_agent(&mut self, imported: Imported, window: &mut Window, cx: &mut Context<Self>) {
        // The original opens the page of an agent without a workspace, which is not here yet.
        let workspace = imported.workspace.filter(|id| !id.trim().is_empty());
        if let Some((host, id)) = self.host().zip(workspace) {
            let key = WorkspaceKey { host, id };
            self.sessions.arriving = Some((key, imported.agent));
            self.show(window, cx);
        }
    }

    /// The user went somewhere else.
    pub(crate) fn await_no_agent(&mut self) {
        self.sessions.arriving = None;
    }

    /// Opens the agent that was waited for, once the daemon told of its workspace.
    pub(crate) fn follow_arrival(&mut self, window: &Window, cx: &mut Context<Self>) {
        let workspaces = &self.told.directory.workspaces;
        let is_there = |(key, _): &mut (WorkspaceKey, String)| workspaces.get(&key.id).is_some();
        if let Some((key, agent)) = self.sessions.arriving.take_if(is_there) {
            if self.selected.as_ref() != Some(&key) {
                self.go_to(key.clone(), window, cx);
            }
            if let Some(tabs) = self.tabs.get_mut(&key) {
                tabs.go_to(Subject::Agent(agent));
            }
        }
    }
}
