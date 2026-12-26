//! A new workspace that starts with a terminal instead of an agent.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Task, Window};
use paseo_client::creation::NewWorkspace;
use paseo_client::terminals::{Place, Terminal};
use paseo_composer::{LastUsed, LaunchTarget as Kept};
use paseo_composer_view::{BoxEvent, Feed, Launching, MessageBox, Purpose};
use paseo_protocol::CreationSnapshotWorkspace as Workspace;
use paseo_terminal::attachment::TerminalId;
use paseo_terminal::profiles::{Launch, Profile};
use paseo_ui::storage::storage;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::new_workspace::Target;
use paseo_workspaces::{HostId, WorkspaceKey};

use paseo_workspaces_view::new_workspace::{Launches, Program};

use crate::boxes::Writes;
use crate::daemon::Daemon;
use crate::new_workspace::Page;
use crate::screens::Screens;
use crate::terminal::default_colors;
use crate::terminals::{Goal, icon_of};

/// The profile that Paseo keeps for a terminal without one.
const BLANK: &str = "blank";

/// The two crates don't know each other.
fn from_kept(kept: &Kept) -> Target {
    match kept {
        Kept::Chat {} => Target::Chat,
        Kept::Terminal { profile_id } if profile_id == BLANK => Target::Shell,
        Kept::Terminal { profile_id } => Target::Profile(profile_id.clone()),
    }
}

fn to_keep(target: &Target) -> Kept {
    let terminal = |id: &str| Kept::Terminal {
        profile_id: id.into(),
    };
    match target {
        Target::Chat => Kept::Chat {},
        Target::Shell => terminal(BLANK),
        Target::Profile(id) => terminal(id),
    }
}

/// What starts in the terminal.
#[derive(Debug, Clone)]
struct Start {
    /// `None` for the user's shell.
    launch: Option<Launch>,
    /// What to type into the shell.
    line: Option<String>,
}

/// What the page needs for it.
#[derive(Default)]
pub(crate) struct Launcher {
    /// What the user chose on this page.
    pub(crate) chosen: Option<Target>,
    /// What the page shows now.
    shown: Target,
    /// What is written in it stays as long as the page, also while the page shows the chat.
    own: Option<Entity<MessageBox>>,
    /// It is there already, but its terminal failed. The next try goes on in it.
    made: Option<Workspace>,
}

impl Page {
    /// The box, if the workspace starts with a terminal.
    pub(crate) fn terminal_box(&self) -> Option<&Entity<MessageBox>> {
        let own = self.launcher.own.as_ref();
        own.filter(|_| self.launcher.shown.is_terminal())
    }
}

impl Screens {
    fn launch_target(&self, page: &Page) -> Target {
        let last = self.new_agents.last.launch_target().map(from_kept);
        let target = page.launcher.chosen.clone().or(last).unwrap_or_default();
        target.there(|id| self.terminal_profile(id).is_some())
    }

    fn terminal_profile(&self, id: &str) -> Option<&Profile> {
        self.told().profiles.iter().find(|profile| profile.id == id)
    }

    fn profile_of(&self, target: &Target) -> Option<&Profile> {
        match target {
            Target::Profile(id) => self.terminal_profile(id),
            Target::Chat | Target::Shell => None,
        }
    }

    pub(crate) fn launches(&self, page: &Page) -> Launches {
        let program = |profile: &Profile| Program {
            id: profile.id.clone(),
            name: profile.name.clone(),
            icon: icon_of(profile),
            command: profile.launch().written(),
        };
        Launches {
            chosen: self.launch_target(page),
            profiles: self.told().profiles.iter().map(program).collect(),
        }
    }

    /// Remembers it for the next new workspace.
    pub(crate) fn keep_target(&mut self, target: &Target, cx: &App) {
        let last = &mut self.new_agents.last;
        last.choose_launch_target(to_keep(target));
        storage(cx).write(LastUsed::NAME, &last.write());
    }

    /// Brings the box for a terminal up to date, if the page shows it.
    pub(crate) fn show_launcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = &self.page else { return };
        let (target, draft) = (self.launch_target(page), page.origin.draft.clone());
        let own = target.is_terminal().then(|| {
            let feed = self.launcher_feed(page, &target);
            match page.launcher.own.clone() {
                Some(own) => {
                    own.update(cx, |own, cx| own.show(feed, cx));
                    own
                }
                None => self.make_launcher_box(&draft, feed, window, cx),
            }
        });
        let Some(page) = &mut self.page else { return };
        let writes = Writes::First(draft);
        if page.launcher.shown != target {
            page.launcher.shown = target;
            // The caret goes to where people write next.
            self.greet_again(&writes);
        }
        if let (Some(own), Some(page)) = (own, &mut self.page) {
            page.launcher.own = Some(own.clone());
            self.greet(writes, &own, window, cx);
        }
    }

    fn launcher_feed(&self, page: &Page, target: &Target) -> Feed {
        let launching = match self.profile_of(target) {
            Some(profile) if profile.takes_prompt() => {
                Launching::Anything(format!("Prompt {}", profile.name).into())
            }
            Some(profile) => Launching::Fixed(profile.launch().written().into()),
            None => {
                Launching::Anything("Run a command, or leave empty for a blank terminal".into())
            }
        };
        Feed {
            purpose: Purpose::Launch(launching),
            is_connected: self.told().is_connected,
            is_locked: page.is_pending,
            ..Feed::default()
        }
    }

    fn make_launcher_box(
        &self,
        draft: &str,
        feed: Feed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<MessageBox> {
        let (name, album) = (
            format!("{draft}-terminal"),
            self.album(self.host().as_ref()),
        );
        let own = cx.new(|cx| MessageBox::new(&name, feed, ("", vec![]), album, window, cx));
        cx.subscribe_in(
            &own,
            window,
            |screens, own, event, window, cx| match event {
                BoxEvent::Send { .. } => {
                    if let Err(why) = screens.launch(window, cx) {
                        own.update(cx, |own, cx| own.sent(Err(why), window, cx));
                    }
                }
                BoxEvent::Resized => {
                    screens.make_room(window, cx);
                    cx.notify();
                }
                // It has nothing for an agent, and nobody keeps what is written there.
                _ => {}
            },
        )
        .detach();
        own
    }

    /// Makes the workspace and its terminal. Fails with what the user has to do first.
    fn launch(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let Some((page, own)) = self.page.as_ref().and_then(|page| {
            let own = page.terminal_box()?;
            Some((page, own))
        }) else {
            return Ok(());
        };
        let (target, text) = (
            page.launcher.shown.clone(),
            own.read(cx).text(cx).to_owned(),
        );
        let (draft, made) = (page.origin.draft.clone(), page.launcher.made.clone());
        self.keep_target(&target, cx);
        let profile = self.profile_of(&target);
        let line = Some(text.trim()).filter(|line| profile.is_none() && !line.is_empty());
        let start = Start {
            launch: profile.map(|profile| profile.launch_with(&text)),
            line: line.map(|line| format!("{line}\r")),
        };
        let has_text = profile.is_none_or(Profile::takes_prompt);
        let host = self.host().ok_or("Host is not connected")?;
        let daemon = self.hosts.daemon(&host).cloned();
        let daemon = daemon.filter(|_| self.hosts.told(&host).is_connected);
        let daemon = daemon.ok_or("Host is not connected")?;
        let making = match made {
            Some(made) => Task::ready(Ok(made)),
            None => {
                let new = NewWorkspace {
                    draft: draft.clone(),
                    source: self.source()?,
                    agent: None,
                    about: if has_text { text } else { String::new() },
                };
                make_empty(&*daemon, new, cx)
            }
        };
        if let Some(page) = &mut self.page {
            page.is_pending = true;
        }
        cx.spawn_in(window, async move |screens, cx| {
            let result = match making.await {
                Ok(workspace) => {
                    let starting = screens.update(cx, |screens, cx| {
                        screens.start_in(&draft, daemon, &workspace, start, cx)
                    });
                    match starting {
                        Ok(starting) => starting.await.map(|terminal| (workspace, terminal)),
                        // The app is closing.
                        Err(_) => return,
                    }
                }
                Err(why) => Err(why),
            };
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.finish_launch(&draft, host, result, window, cx);
                screens.show(window, cx);
            });
        })
        .detach();
        window.blur(cx);
        self.show(window, cx);
        Ok(())
    }

    /// Starts the terminal in the new workspace, also if the user has left the page.
    fn start_in(
        &mut self,
        draft: &str,
        daemon: Rc<dyn Daemon>,
        workspace: &Workspace,
        start: Start,
        cx: &mut Context<Self>,
    ) -> Task<Result<Terminal, String>> {
        let page = self.page.as_mut();
        if let Some(page) = page.filter(|page| page.origin.draft == draft) {
            page.launcher.made = Some(workspace.clone());
        }
        let Some(folder) = workspace.workspace_directory.clone() else {
            return Task::ready(Err("Workspace path is not available yet".into()));
        };
        let place = Place {
            workspace: workspace.id.clone(),
            folder,
        };
        let colors = default_colors(&cx.theme().colors.terminal);
        let making = daemon.create_terminal(place, start.launch, colors, cx);
        cx.spawn(async move |_, _| {
            let terminal = making.await?.ok_or_else(failed)?;
            if let Some(line) = start.line {
                daemon.tell_terminal(TerminalId(terminal.id.clone()).input(line));
            }
            Ok(terminal)
        })
    }

    /// Whoever left the page stays where they are.
    fn finish_launch(
        &mut self,
        draft: &str,
        host: HostId,
        result: Result<(Workspace, Terminal), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.page.as_mut();
        let page = page.filter(|page| page.origin.draft == draft);
        match (result, page) {
            (Ok((workspace, terminal)), Some(_)) => {
                let key = WorkspaceKey {
                    host,
                    id: workspace.id,
                };
                self.awaited = Some(key.clone());
                self.go_to(key.clone(), cx);
                self.go_to_new_terminal(&key, &Goal::Here, terminal);
            }
            (Ok(_), None) => {}
            (Err(why), Some(page)) => {
                page.is_pending = false;
                if let Some(own) = page.launcher.own.clone() {
                    own.update(cx, |own, cx| own.sent(Err(why), window, cx));
                }
            }
            (Err(why), None) => {
                toast::show(Toast::error(why), cx);
            }
        }
    }
}

fn make_empty(
    daemon: &dyn Daemon,
    new: NewWorkspace,
    cx: &mut App,
) -> Task<Result<Workspace, String>> {
    let made = Rc::new(RefCell::new(None));
    let own = made.clone();
    let ready = move |workspace, _: &mut App| {
        own.replace(Some(workspace));
    };
    let answer = daemon.make_workspace(new, Box::new(ready), cx);
    cx.spawn(async move |_| {
        answer.await.map_err(|why| why.to_string())?;
        made.take().ok_or_else(failed)
    })
}

fn failed() -> String {
    "Failed to create worktree".into()
}
