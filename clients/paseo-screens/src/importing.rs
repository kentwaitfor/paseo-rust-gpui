//! Importing a session: the sheet for it, and what it needs of a daemon.

use gpui::prelude::*;
use gpui::{
    AnyView, App, Context, Div, Entity, MouseButton, SharedString, WeakEntity, Window, div,
};
use paseo_client::providers::Catalog;
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::pill::{self, pill};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon};
use paseo_ui::tight::tight;
use paseo_workspaces::adding::Wish as NewProject;
use paseo_workspaces::importing::{
    self, Found, Goal, Home, Provider, Question, Scope, Target, Wish,
};
use paseo_workspaces::{HostId, Subject, WorkspaceKey};
use paseo_workspaces_view::{ImportSession, ImportSessionEvent, names};

use crate::beside::is_compact;
use crate::boxes::SPACE;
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

/// The button on the page for a new workspace, at the end of the header of a phone.
struct ImportButton(WeakEntity<Screens>);

impl Render for ImportButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A press on it does not move the window.
        div()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(button(
                self.0.clone(),
                Look::Bare,
                Sizing::Touch,
                window,
                cx,
            ))
    }
}

fn button(
    screens: WeakEntity<Screens>,
    look: Look,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Control {
    TextButton::new(crate::names::NEW_WORKSPACE_IMPORT, "Import session", look)
        .icon(Icon::Import)
        .draw(sizing, window, cx)
        .on_click(Box::new(move |_, window, cx| {
            // Without the screens there is nothing to import into.
            let _ = screens.update(cx, |screens, cx| {
                screens.ask_for_session(Goal::Begin, window, cx);
            });
        }))
}

impl Screens {
    pub(crate) fn import_on_phones(cx: &mut Context<Self>) -> AnyView {
        let screens = cx.weak_entity();
        cx.new(|_| ImportButton(screens)).into()
    }

    /// Below the box of a wide window.
    pub(crate) fn draw_import(window: &Window, cx: &Context<Self>) -> Div {
        let button = button(cx.weak_entity(), Look::Faint, Sizing::Pointer, window, cx);
        div().flex_none().flex().px(SPACE).pt(SPACE).child(button)
    }

    /// Above the box of a new agent in a workspace.
    pub(crate) fn draw_import_above(window: &Window, cx: &Context<Self>) -> Div {
        const LABEL: &str = "Import session";
        let name = crate::names::NEW_AGENT_IMPORT;
        let group = SharedString::from(name.as_str().to_owned());
        let colors = &cx.theme().colors;
        let (muted, bright) = (colors.foreground_muted, colors.foreground);
        let button = pill((name.clone(), LABEL), false, window, cx)
            .group(group.clone())
            .child(
                Icon::Import
                    .draw(icon::SM, Sizing::Pointer)
                    .text_color(muted),
            )
            .child(
                div()
                    // Without an ID, GPUI doesn't color text for this.
                    .id("label")
                    .group_hover(group, move |label| label.text_color(bright))
                    .child(tight(LABEL)),
            );
        let button = Control::new(name, button, Ring::Around(pill::RADIUS)).on_click(Box::new(
            cx.listener(|screens, _, window, cx| screens.import_here(window, cx)),
        ));
        div()
            .flex_none()
            .px(SPACE)
            .py(pill::below(is_compact(window)))
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(cx.theme().content_width)
                    .flex()
                    .child(button),
            )
    }

    fn import_target(&self) -> Target {
        let id = self.host().map(|id| id.0).unwrap_or_default();
        Target {
            name: self.told().name.clone().unwrap_or(id),
            is_connected: self.told().is_connected,
            can: self.told().sessions,
        }
    }

    /// Opens the sheet.
    pub(crate) fn ask_for_session(
        &mut self,
        goal: Goal,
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
        sheet.update(cx, |sheet, cx| sheet.open(goal, window, cx));
        // Without the shell nobody can import anything.
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::IMPORTING, sheet, window, cx);
        });
    }

    /// Opens the sheet with the sessions of the open workspace.
    pub(crate) fn import_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.workspace().zip(self.folder());
        let scope = place.map(|(own, folder)| Scope {
            workspace: own.id.clone(),
            folder: folder.to_owned(),
        });
        if let Some(scope) = scope {
            self.ask_for_session(Goal::Fill(scope), window, cx);
        }
    }

    /// Tells the sheet what is new.
    pub(crate) fn follow_import(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sheet) = &self.sessions.sheet {
            let target = self.import_target();
            let projects = importing::projects(&self.told().directory.workspaces);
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
        let host = self.host();
        let Some(daemon) = host.and_then(|host| self.hosts.daemon(&host)) else {
            return;
        };
        match event.clone() {
            ImportSessionEvent::FollowProviders(folder) => {
                daemon.follow_session_providers(Some(folder.as_deref()));
            }
            ImportSessionEvent::Closed => daemon.follow_session_providers(None),
            ImportSessionEvent::Ask(question, attempt) => {
                let answer = daemon.list_sessions(&question);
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
        let Some(host) = self.host() else { return };
        let Some(daemon) = self.hosts.daemon(&host).cloned() else {
            return;
        };
        let (imported, sheet) = (daemon.import_session(&wish), sheet.downgrade());
        cx.spawn_in(window, async move |screens, cx| {
            let imported = match imported.await {
                Ok(imported) => imported,
                Err(_) => {
                    let _ = sheet.update_in(cx, |sheet, window, cx| sheet.fail(window, cx));
                    return;
                }
            };
            let _ = sheet.update_in(cx, |sheet, window, cx| sheet.succeed(window, cx));
            if !matches!(wish.home, Home::Workspace(_)) {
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
                screens.await_agent(host, imported, window, cx);
            });
        })
        .detach();
    }

    fn await_agent(
        &mut self,
        host: HostId,
        imported: Imported,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The original opens the page of an agent without a workspace, which is not here yet.
        let workspace = imported.workspace.filter(|id| !id.trim().is_empty());
        if let Some(id) = workspace {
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
    pub(crate) fn follow_arrival(&mut self, cx: &mut Context<Self>) {
        let is_there = |(key, _): &mut (WorkspaceKey, String)| self.hosts.workspace(key).is_some();
        if let Some((key, agent)) = self.sessions.arriving.take_if(is_there) {
            if self.selected.as_ref() != Some(&key) {
                self.go_to(key.clone(), cx);
            }
            if let Some(tabs) = self.tabs.get_mut(&key) {
                tabs.go_to(Subject::Agent(agent));
            }
        }
    }
}
