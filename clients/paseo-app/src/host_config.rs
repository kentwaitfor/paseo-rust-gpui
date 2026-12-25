//! The settings of a daemon for the settings of the app.

use gpui::{App, Task};
use paseo_client::daemon_config::unchanged;
use paseo_client::hello::ServerInfo;
use paseo_network::Client;
use paseo_protocol::{
    AgentSkillOperation, AgentSkillSelection, AgentSkillSelectionAll, AgentSkillSelectionCustom,
    AgentSkillsGetStatusRequest, AgentSkillsGetStatusResponsePayloadState as WireState,
    AgentSkillsReconcileRequest, AgentSkillsSaveSelectionRequest, AgentSkillsUninstallRequest,
    MutableDaemonConfig, MutableDaemonConfigPatch, MutableDaemonConfigPatchBrowserTools,
    MutableDaemonConfigPatchMcp, MutableDaemonToolGroups, MutableDaemonToolsConfigPatch,
};
use paseo_settings::host::{Change, HostSettings, ToolGroup, Tools};
use paseo_settings::skills::{Saved, Selection, Skills, State, Work};
use paseo_settings_view::HostStore;

use crate::daemon::why;
use crate::project_config::Remote;

/// Since 0.18.2 a daemon has settings for each group of tools.
fn has_tool_groups(server: Option<&ServerInfo>) -> bool {
    server.is_some_and(|server| server.can("daemonToolsConfig"))
}

pub(crate) fn settings(config: &MutableDaemonConfig, server: Option<&ServerInfo>) -> HostSettings {
    let tools = config.tools.as_ref();
    let is_on = tools.map_or(config.mcp.inject_into_agents, |tools| tools.enabled);
    let groups = tools.and_then(|tools| tools.groups.as_ref());
    let chosen = |group| {
        let chosen = groups.and_then(|groups| match group {
            ToolGroup::Orchestration => groups.orchestration,
            ToolGroup::Schedules => groups.schedules,
            ToolGroup::ChangeRequests => groups.change_requests,
            ToolGroup::Browser => groups.browser,
        });
        let browser = config.browser_tools.as_ref();
        let browser = browser.and_then(|browser| browser.enabled);
        chosen.or(browser.filter(|_| group == ToolGroup::Browser))
    };
    HostSettings {
        tools: Tools::new(is_on, has_tool_groups(server), chosen),
        system_prompt: config.append_system_prompt.clone().unwrap_or_default(),
    }
}

/// None if this daemon doesn't know what should change.
fn patch(change: Change, has_groups: bool) -> Option<MutableDaemonConfigPatch> {
    let tools = |enabled, groups| MutableDaemonToolsConfigPatch {
        enabled,
        groups,
        extra: Default::default(),
    };
    let patch = unchanged();
    Some(match change {
        Change::Tools(is_on) if has_groups => MutableDaemonConfigPatch {
            tools: Some(tools(Some(is_on), None)),
            ..patch
        },
        Change::Tools(is_on) => MutableDaemonConfigPatch {
            mcp: Some(MutableDaemonConfigPatchMcp {
                inject_into_agents: Some(is_on),
                extra: Default::default(),
            }),
            ..patch
        },
        Change::ToolGroup(group, is_on) if has_groups => {
            let only = |own| (own == group).then_some(is_on);
            let groups = MutableDaemonToolGroups {
                orchestration: only(ToolGroup::Orchestration),
                schedules: only(ToolGroup::Schedules),
                change_requests: only(ToolGroup::ChangeRequests),
                browser: only(ToolGroup::Browser),
                extra: Default::default(),
            };
            MutableDaemonConfigPatch {
                tools: Some(tools(None, Some(groups))),
                ..patch
            }
        }
        Change::ToolGroup(ToolGroup::Browser, is_on) => MutableDaemonConfigPatch {
            browser_tools: Some(MutableDaemonConfigPatchBrowserTools {
                enabled: Some(is_on),
                extra: Default::default(),
            }),
            ..patch
        },
        Change::ToolGroup(..) => return None,
        Change::SystemPrompt(prompt) => MutableDaemonConfigPatch {
            append_system_prompt: Some(prompt),
            ..patch
        },
    })
}

/// All answers about skills say the same, each in a type of its own.
macro_rules! skills {
    ($told:expr) => {
        skills(
            $told.state,
            &$told.ops,
            $told.available.clone(),
            &$told.selection,
        )
    };
}

fn skills(
    state: WireState,
    work: &[AgentSkillOperation],
    available: Vec<String>,
    selection: &AgentSkillSelection,
) -> Skills {
    let work = work.iter().map(|work| match work {
        AgentSkillOperation::Add(skill) => (Work::Add, skill.name.clone()),
        AgentSkillOperation::Update(skill) => (Work::Update, skill.name.clone()),
        AgentSkillOperation::Delete(skill) => (Work::Delete, skill.name.clone()),
    });
    Skills {
        state: match state {
            WireState::NotInstalled => State::NotInstalled,
            WireState::UpToDate => State::UpToDate,
            WireState::Drift => State::Drifted,
        },
        work: work.collect(),
        available,
        selection: match selection {
            AgentSkillSelection::Custom(own) => {
                Selection::Some(own.skills.iter().cloned().collect())
            }
            AgentSkillSelection::All(_) => Selection::All,
        },
    }
}

fn wire(selection: Selection) -> AgentSkillSelection {
    match selection {
        Selection::All => AgentSkillSelection::All(Box::new(AgentSkillSelectionAll {
            mode: Default::default(),
        })),
        Selection::Some(skills) => {
            AgentSkillSelection::Custom(Box::new(AgentSkillSelectionCustom {
                mode: Default::default(),
                skills: skills.into_iter().collect(),
            }))
        }
    }
}

async fn change(client: Client, change: Change) -> Result<(), String> {
    let has_groups = has_tool_groups(client.status().server.as_deref());
    let written = client.change_daemon_config(move |_| patch(change, has_groups));
    match written.await {
        Ok(true) => Ok(()),
        Ok(false) => Err("Host is not connected".into()),
        Err(failure) => Err(why(failure)),
    }
}

impl HostStore for Remote {
    fn change(&self, wanted: Change, cx: &App) -> Task<Result<(), String>> {
        let client = self.0.clone();
        cx.spawn(async move |_| change(client, wanted).await)
    }

    fn skills(&self, cx: &App) -> Task<Result<Skills, String>> {
        let client = self.0.clone();
        let asked = AgentSkillsGetStatusRequest {
            r#type: Default::default(),
            request_id: String::new(),
        };
        cx.spawn(async move |_| {
            let answer = client.ask(asked).await.map_err(why)?;
            Ok(skills!(answer.payload))
        })
    }

    fn install_skills(&self, cx: &App) -> Task<Result<Skills, String>> {
        let client = self.0.clone();
        let asked = AgentSkillsReconcileRequest {
            r#type: Default::default(),
            request_id: String::new(),
        };
        cx.spawn(async move |_| {
            let answer = client.ask(asked).await.map_err(why)?;
            Ok(skills!(answer.payload))
        })
    }

    fn uninstall_skills(&self, cx: &App) -> Task<Result<Skills, String>> {
        let client = self.0.clone();
        let asked = AgentSkillsUninstallRequest {
            r#type: Default::default(),
            request_id: String::new(),
        };
        cx.spawn(async move |_| {
            let answer = client.ask(asked).await.map_err(why)?;
            Ok(skills!(answer.payload))
        })
    }

    fn select_skills(
        &self,
        selection: Selection,
        agreed: Vec<String>,
        cx: &App,
    ) -> Task<Result<Saved, String>> {
        let client = self.0.clone();
        let asked = AgentSkillsSaveSelectionRequest {
            r#type: Default::default(),
            request_id: String::new(),
            selection: wire(selection),
            confirmed_removals: Some(agreed),
        };
        cx.spawn(async move |_| {
            let answer = client.ask(asked).await.map_err(why)?;
            let told = &answer.payload;
            Ok(match &told.confirmation_required {
                Some(asks) => Saved::Deletes(asks.removals.clone()),
                None => Saved::Done(skills!(told)),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn read(config: Value) -> Tools {
        let config = serde_json::from_value(config).expect("settings of a daemon");
        settings(&config, None).tools
    }

    fn written(wanted: Change, has_groups: bool) -> Value {
        serde_json::to_value(patch(wanted, has_groups)).expect("a patch")
    }

    #[test]
    fn an_older_daemon_says_it_in_its_own_words() {
        let tools = read(json!({
            "mcp": { "injectIntoAgents": false }, "browserTools": { "enabled": true },
        }));
        assert!(!tools.is_on && tools.is_group_on(ToolGroup::Browser));
        let off = written(Change::Tools(false), false);
        assert_eq!(off, json!({ "mcp": { "injectIntoAgents": false } }));
        let browser = written(Change::ToolGroup(ToolGroup::Browser, true), false);
        assert_eq!(browser, json!({ "browserTools": { "enabled": true } }));
        let schedules = written(Change::ToolGroup(ToolGroup::Schedules, true), false);
        assert_eq!(schedules, Value::Null);
    }

    #[test]
    fn one_change_names_nothing_else() {
        let tools = read(json!({
            "mcp": { "injectIntoAgents": false },
            "browserTools": { "enabled": true },
            "tools": { "enabled": true, "groups": { "schedules": false, "browser": false } },
        }));
        let on = ToolGroup::ALL.map(|group| tools.is_group_on(group));
        assert_eq!((tools.is_on, on), (true, [true, false, true, false]));
        let off = written(Change::Tools(false), true);
        assert_eq!(off, json!({ "tools": { "enabled": false } }));
        let watching = written(Change::ToolGroup(ToolGroup::ChangeRequests, false), true);
        let groups = json!({ "tools": { "groups": { "changeRequests": false } } });
        assert_eq!(watching, groups);
        let prompt = written(Change::SystemPrompt("Be brief.".into()), true);
        assert_eq!(prompt, json!({ "appendSystemPrompt": "Be brief." }));
    }
}
