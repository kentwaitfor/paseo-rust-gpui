//! What the user does with the scripts of a workspace: starting, stopping and seeing them.

use std::collections::BTreeMap;

use gpui::{ClipboardItem, Context, Entity, Window};
use paseo_client::Failure;
use paseo_client::terminals;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{Restarts, Script, Subject, TerminalId, WorkspaceKey};
use paseo_workspaces_view::{Scripts, ScriptsEvent, ScriptsView};

use crate::screens::Screens;

/// What the daemon has not done yet.
#[derive(Default)]
pub(crate) struct Runs {
    restarts: Restarts,
    /// How many scripts of each workspace it was asked to start and to stop.
    starting: BTreeMap<WorkspaceKey, usize>,
    stopping: BTreeMap<WorkspaceKey, usize>,
}

fn one_more(counts: &mut BTreeMap<WorkspaceKey, usize>, key: &WorkspaceKey) {
    *counts.entry(key.clone()).or_default() += 1;
}

fn one_less(counts: &mut BTreeMap<WorkspaceKey, usize>, key: &WorkspaceKey) {
    if let Some(count) = counts.get_mut(key) {
        *count -= 1;
        if *count == 0 {
            counts.remove(key);
        }
    }
}

impl Screens {
    pub(crate) fn show_scripts(&self, cx: &mut Context<Self>) {
        let none = terminals::List::default();
        let scripts = self.selected.as_ref().map(|key| {
            let said = self.workspace().and_then(|said| said.scripts.as_deref());
            let terminals = self.lists.get(key).unwrap_or(&none);
            let machine = self.told().url_host.as_deref();
            Scripts {
                all: Script::all(said.unwrap_or_default(), terminals, machine),
                is_starting: self.runs.starting.contains_key(key),
                is_stopping: self.runs.stopping.contains_key(key),
            }
        });
        let view = self.header.read(cx).scripts().clone();
        view.update(cx, |view, cx| view.show(scripts.unwrap_or_default(), cx));
    }

    pub(crate) fn hear_scripts(
        &mut self,
        _: &Entity<ScriptsView>,
        event: &ScriptsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.selected.clone() else {
            return;
        };
        match event {
            ScriptsEvent::Start(name) => self.start_script(&key, name, window, cx),
            ScriptsEvent::Stop(name) => self.stop_script(&key, name, window, cx),
            ScriptsEvent::Restart(name) => {
                self.runs.restarts.begin(&key, name);
                self.stop_script(&key, name, window, cx);
            }
            ScriptsEvent::View(terminal) => {
                if let Some(tabs) = self.tabs.get_mut(&key) {
                    tabs.go_to(Subject::Terminal(terminal.clone()));
                }
            }
            ScriptsEvent::Open(link) => self.open_service(&link.url, window, cx),
            ScriptsEvent::Copy(link) => {
                cx.write_to_clipboard(ClipboardItem::new_string(link.url.clone()));
                toast::show(Toast::copied(Some(&link.label)), cx);
            }
        }
        self.show(window, cx);
    }

    /// Starts those again that have stopped for it by now, also in workspaces that are not to see.
    pub(crate) fn restart_scripts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = self.runs.restarts.workspaces();
        let here = waiting.filter(|key| self.hosts.knows(&key.host));
        for key in here.cloned().collect::<Vec<_>>() {
            let said = self.hosts.workspace(&key);
            let scripts = said.and_then(|said| said.scripts.as_deref());
            let due = self.runs.restarts.due(&key, scripts.unwrap_or_default());
            for name in due {
                self.start_script(&key, &name, window, cx);
            }
        }
    }

    fn start_script(
        &mut self,
        key: &WorkspaceKey,
        name: &str,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some(daemon) = self.hosts.daemon(&key.host) else {
            return;
        };
        one_more(&mut self.runs.starting, key);
        let started = daemon.start_script(&key.id, name);
        let key = key.clone();
        cx.spawn_in(window, async move |screens, cx| {
            let started = started.await;
            // There may be no window any more.
            let _ = screens.update_in(cx, |screens, window, cx| {
                one_less(&mut screens.runs.starting, &key);
                match started {
                    Ok(terminal) => {
                        if let Some((id, tabs)) = terminal.zip(screens.tabs.get_mut(&key)) {
                            tabs.go_to_started(id);
                        }
                    }
                    Err(failure) => complain(failure, cx),
                }
                screens.show(window, cx);
            });
        })
        .detach();
    }

    fn stop_script(
        &mut self,
        key: &WorkspaceKey,
        name: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let said = self.hosts.workspace(key);
        let mut scripts = said
            .into_iter()
            .flat_map(|said| said.scripts.iter().flatten());
        let script = scripts.find(|script| script.script_name == name);
        let terminal = script.and_then(|script| script.terminal_id.clone().flatten());
        let Some(terminal) = terminal else {
            self.runs.restarts.give_up(key, name);
            toast::show(Toast::error(format!("Failed to stop {name}")), cx);
            return;
        };
        let Some(daemon) = self.hosts.daemon(&key.host) else {
            return;
        };
        one_more(&mut self.runs.stopping, key);
        let stopped = daemon.stop_script(name, &TerminalId::new(terminal));
        let (key, name) = (key.clone(), name.to_owned());
        cx.spawn_in(window, async move |screens, cx| {
            let stopped = stopped.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                one_less(&mut screens.runs.stopping, &key);
                if let Err(failure) = stopped {
                    screens.runs.restarts.give_up(&key, &name);
                    complain(failure, cx);
                }
                screens.show(window, cx);
            });
        })
        .detach();
    }
}

/// The daemon's own words are enough.
fn complain(failure: Failure, cx: &mut Context<Screens>) {
    let why = match failure {
        Failure::Refused { error, .. } => error,
        failure => failure.to_string(),
    };
    toast::show(Toast::error(why), cx);
}
