//! The setup that opens over a daemon without projects, at the first start of the app.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyView, App, Context, Entity, SharedString, Task, WeakEntity, Window};
use paseo_client::daemon_config::unchanged;
use paseo_client::directory::Progress;
use paseo_network::Client;
use paseo_protocol::{
    MutableDaemonConfig, MutableDaemonConfigPatch, MutableDaemonConfigPatchMcp,
    MutableDaemonToolsConfigPatch,
};
use paseo_settings_view::Choices;
use paseo_setup::{Host, RECORD, Record, Visit};
use paseo_setup_view::{FirstSetup, SetupEvent, names::SETUP};
use paseo_ui::shell::{Asked, Shell};
use paseo_ui::storage::Storage;
use paseo_ui::toast::{self, Toast};

use crate::hosts::now;
use crate::project_config::projects;

/// The feature of daemons that keep the tools apart from their server for MCP.
const HAS_TOOLS: &str = "daemonToolsConfig";

/// Leads the setup. The daemon that it is for is the first one that the app knows.
pub(crate) struct Guide {
    shell: WeakEntity<Shell>,
    setup: Entity<FirstSetup>,
    storage: Rc<dyn Storage>,
    client: Option<Client>,
    _projects: Option<Task<()>>,
}

impl Guide {
    pub(crate) fn new(
        shell: &Entity<Shell>,
        choices: Entity<Choices>,
        providers: AnyView,
        storage: Rc<dyn Storage>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let record = storage.read(RECORD).and_then(|text| Record::read(&text));
        // As in Paseo, a phone app is set up from a computer.
        let is_done = cfg!(target_os = "ios") || record.is_some();
        let setup = cx.new(|_| FirstSetup::new(is_done, choices, providers));
        let shell = shell.downgrade();
        cx.new(|cx| {
            cx.subscribe_in(&setup, window, Self::hear).detach();
            Self {
                shell,
                setup,
                storage,
                client: None,
                _projects: None,
            }
        })
    }

    /// Whether the setup may still open. Until then the logo stays, so that nobody sees an empty
    /// app before it.
    pub(crate) fn is_deciding(&self, cx: &App) -> bool {
        self.setup.read(cx).is_deciding()
    }

    /// Shows it once more, from its first step.
    pub(crate) fn reopen(&self, cx: &mut Context<Self>) {
        self.setup.update(cx, FirstSetup::reopen);
    }

    /// The setup is for this daemon from now on.
    pub(crate) fn follow(&mut self, client: Client, cx: &mut Context<Self>) {
        let mut directory = client.directory();
        // The last step needs its settings.
        drop(client.daemon_config());
        self.client = Some(client);
        self._projects = Some(cx.spawn(async move |guide, cx| {
            let mut next = Some(directory.shown());
            while let Some(shown) = next {
                let all = projects("", "", &shown).all;
                let folders: Vec<_> = all.into_iter().map(|project| project.root).collect();
                let told = guide.update(cx, |guide, cx| {
                    guide.look(folders, &shown.workspaces_progress, cx);
                });
                if told.is_err() {
                    break;
                }
                next = directory.changed().await;
            }
        }));
    }

    fn look(&mut self, projects: Vec<SharedString>, progress: &Progress, cx: &mut Context<Self>) {
        let is_ready = matches!(progress, Progress::Ready);
        let host = Host {
            is_connected: true,
            has_projects: is_ready.then_some(!projects.is_empty()),
        };
        self.setup.update(cx, |setup, cx| {
            setup.set_projects(projects, cx);
            setup.look_at(host, cx);
        });
        if !self.is_deciding(cx) || matches!(progress, Progress::Failed(_)) {
            let _ = self.shell.update(cx, |shell, cx| shell.start(cx));
        }
    }

    fn hear(
        &mut self,
        setup: &Entity<FirstSetup>,
        event: &SetupEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SetupEvent::Opened => {
                let setup = setup.clone();
                let _ = self.shell.update(cx, |shell, cx| {
                    shell.open_sheet(SETUP, setup, window, cx);
                });
            }
            SetupEvent::AddProject => {
                let _ = self.shell.update(cx, |_, cx| cx.emit(Asked::AddProject));
            }
            SetupEvent::UseTools { is_on, visit } => self.use_tools(*is_on, *visit, cx),
            SetupEvent::Completed => {
                self.storage.write(RECORD, &Record::new(now()).to_text());
            }
        }
    }

    fn use_tools(&self, is_on: bool, visit: Visit, cx: &Context<Self>) {
        let client = self.client.clone();
        let setup = self.setup.downgrade();
        cx.spawn(async move |_, cx| {
            let has_worked = match client {
                Some(client) => turn_tools(&client, is_on).await,
                None => false,
            };
            // The app may be closed by now.
            let _ = setup.update(cx, |setup, cx| {
                if !has_worked {
                    toast::show(Toast::error("Unable to update tools."), cx);
                }
                setup.applied(visit, has_worked, cx);
            });
        })
        .detach();
    }
}

/// False if the daemon did not do it, or did not tell its settings yet.
async fn turn_tools(client: &Client, is_on: bool) -> bool {
    let server = client.status().server;
    let has_tools = server.is_some_and(|server| server.can(HAS_TOOLS));
    if client.daemon_config().shown().config.is_none() {
        return false;
    }
    let changed = client.change_daemon_config(move |config| patch(config, is_on, has_tools));
    changed.await.is_ok()
}

/// What to write, if the tools are not like that already. Which of them there are is up to the
/// settings.
fn patch(
    config: &MutableDaemonConfig,
    is_on: bool,
    has_tools: bool,
) -> Option<MutableDaemonConfigPatch> {
    let tools = config.tools.as_ref().map(|tools| tools.enabled);
    if tools.unwrap_or(config.mcp.inject_into_agents) == is_on {
        return None;
    }
    let mut patch = unchanged();
    if has_tools {
        patch.tools = Some(MutableDaemonToolsConfigPatch {
            enabled: Some(is_on),
            groups: None,
            extra: Default::default(),
        });
    } else {
        patch.mcp = Some(MutableDaemonConfigPatchMcp {
            inject_into_agents: Some(is_on),
            extra: Default::default(),
        });
    }
    Some(patch)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn written(config: Value, is_on: bool, has_tools: bool) -> Value {
        let mut whole = json!({
            "mcp": { "injectIntoAgents": true },
            "browserTools": { "enabled": false },
            "providers": {},
            "metadataGeneration": { "providers": [] },
            "autoArchiveAfterMerge": false,
            "enableTerminalAgentHooks": false,
            "appendSystemPrompt": "",
        });
        let whole_fields = whole.as_object_mut().unwrap();
        whole_fields.extend(config.as_object().unwrap().clone());
        let config = serde_json::from_value(whole).expect("settings");
        serde_json::to_value(patch(&config, is_on, has_tools)).unwrap()
    }

    #[test]
    fn only_the_main_switch_is_written_and_only_if_it_changes() {
        let on = json!({ "tools": { "enabled": true, "groups": { "browser": true } } });
        assert_eq!(written(on.clone(), true, true), Value::Null);
        assert_eq!(
            written(on, false, true),
            json!({ "tools": { "enabled": false } })
        );
        let old = json!({ "mcp": { "injectIntoAgents": false } });
        assert_eq!(written(old.clone(), false, false), Value::Null);
        assert_eq!(
            written(old, true, false),
            json!({ "mcp": { "injectIntoAgents": true } })
        );
    }
}
