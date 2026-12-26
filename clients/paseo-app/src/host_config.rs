//! The settings of a daemon for the settings of the app.

use std::collections::BTreeMap;

use gpui::{App, Task};
use paseo_client::daemon_config::unchanged;
use paseo_client::hello::ServerInfo;
use paseo_network::Client;
use paseo_protocol::{
    AgentSkillOperation, AgentSkillSelection, AgentSkillSelectionAll, AgentSkillSelectionCustom,
    AgentSkillsGetStatusRequest, AgentSkillsGetStatusResponsePayloadState as WireState,
    AgentSkillsReconcileRequest, AgentSkillsSaveSelectionRequest, AgentSkillsUninstallRequest,
    MutableDaemonConfig, MutableDaemonConfigPatch, MutableDaemonConfigPatchBrowserTools,
    MutableDaemonConfigPatchMcp, MutableDaemonConfigPatchMetadataGeneration,
    MutableDaemonConfigPatchMetadataGenerationProvidersItem as Writer,
    MutableDaemonConfigPatchProvidersValue,
    MutableDaemonConfigPatchProvidersValueAdditionalModelsItem as AddedModel,
    MutableDaemonToolGroups, MutableDaemonToolsConfigPatch, ProviderSnapshotEntry,
    ProviderSnapshotEntryStatus as WireStatus, TerminalProfile,
};
use paseo_settings::host::{
    Change, HostSettings, Metadata, OwnModel, RESUME_PROMPT, Resume, Runtime, ToolGroup, Tools,
};
use paseo_settings::providers::{Choices, Chosen, Model, Provider, ProviderChange, Status};
use paseo_settings::skills::{Saved, Selection, Skills, State, Work};
use paseo_settings::terminals::{Profile, ProfileChange};
use paseo_settings_view::{HostStore, Tell};

use crate::daemon::why;
use crate::host_lifecycle;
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
    let profiles = config.terminal_profiles.clone();
    let profiles = profiles.unwrap_or_else(own_profiles);
    let can = |feature| server.is_some_and(|server| server.can(feature));
    let resume = can("resumeOnStartupSetting").then(|| Resume {
        is_on: config.resume_on_startup == Some(true),
        prompt: config
            .resume_prompt
            .clone()
            .unwrap_or_else(|| RESUME_PROMPT.into()),
    });
    let releases_idle = config.idle_runtime_cleanup != Some(false);
    let runtime = Runtime {
        resume,
        releases_idle: can("idleRuntimeCleanupSetting").then_some(releases_idle),
    };
    let told = config.metadata_generation.as_ref();
    let model = told.and_then(|told| told.providers.as_ref()?.first());
    let model = model.map(|own| OwnModel {
        provider: own.provider.clone(),
        model: own.model.clone().unwrap_or_default(),
    });
    let told = told.and_then(|told| told.instructions.clone());
    let instructions = can("metadataGenerationInstructions").then(|| told.unwrap_or_default());
    HostSettings {
        runtime,
        providers: Choices {
            of: chosen_models(config),
            has_shown: can("providerShownModels"),
        },
        archives_merged: config.auto_archive_after_merge == Some(true),
        metadata: Some(Metadata {
            model,
            instructions,
        }),
        tools: Tools::new(is_on, has_tool_groups(server), chosen),
        system_prompt: config.append_system_prompt.clone().unwrap_or_default(),
        has_terminal_hooks: config.enable_terminal_agent_hooks == Some(true),
        terminal_profiles: Some(profiles.iter().map(profile).collect()),
    }
}

fn chosen_models(config: &MutableDaemonConfig) -> BTreeMap<String, Chosen> {
    let told = config.providers.iter().flatten();
    let told = told.map(|(id, told)| {
        let added = told.additional_models.iter().flatten();
        let added = added.map(|model| Model {
            id: model.id.clone(),
            label: model.label.clone(),
            description: model.description.clone(),
        });
        let chosen = Chosen {
            added: added.collect(),
            shown: told.shown_models.clone().unwrap_or_default(),
        };
        (id.clone(), chosen)
    });
    told.collect()
}

/// The providers as the settings show them.
pub(crate) fn providers(told: &[ProviderSnapshotEntry]) -> Vec<Provider> {
    let one = |told: &ProviderSnapshotEntry| {
        let models = told.models.iter().flatten();
        let models = models.filter(|model| model.is_selectable != Some(false));
        let models = models.map(|model| Model {
            id: model.id.clone(),
            label: model.label.clone(),
            description: model.description.clone().filter(|text| !text.is_empty()),
        });
        Provider {
            id: told.provider.clone(),
            label: told.label.clone().unwrap_or_else(|| told.provider.clone()),
            // Older daemons don't say it, and have no switch.
            is_on: told.enabled != Some(false),
            status: match told.status {
                WireStatus::Ready => Status::Ready,
                WireStatus::Loading => Status::Loading,
                WireStatus::Unavailable => Status::Unavailable,
                WireStatus::Error => Status::Failed(told.error.clone()),
            },
            models: models.collect(),
            answered: told.fetched_at.clone(),
            docs: told.docs_url.clone(),
        }
    };
    told.iter().map(one).collect()
}

/// None if nothing would change.
fn change_provider(
    config: &MutableDaemonConfig,
    id: String,
    change: ProviderChange,
) -> Option<MutableDaemonConfigPatch> {
    let told = config.providers.as_ref();
    let told = told.and_then(|told| told.get(&id)?.additional_models.clone());
    let mut added = told.unwrap_or_default();
    let count = added.len();
    let mut patch = MutableDaemonConfigPatchProvidersValue {
        paseo_tools: None,
        enabled: None,
        additional_models: None,
        shown_models: None,
        extra: Default::default(),
    };
    match change {
        ProviderChange::Turn(is_on) => patch.enabled = Some(is_on),
        ProviderChange::Show(models) => patch.shown_models = Some(models),
        ProviderChange::AddModel(model) if added.iter().any(|own| own.id == model) => return None,
        ProviderChange::AddModel(model) => {
            added.push(AddedModel {
                id: model.clone(),
                label: model,
                description: None,
                is_default: None,
                extra: Default::default(),
            });
            patch.additional_models = Some(added);
        }
        ProviderChange::RemoveModel(model) => {
            added.retain(|own| own.id != model);
            if added.len() == count {
                return None;
            }
            patch.additional_models = Some(added);
        }
    }
    Some(MutableDaemonConfigPatch {
        providers: Some([(id, patch)].into_iter().collect()),
        ..unchanged()
    })
}

/// What Paseo has before anybody changed the list. The last argument says where a prompt goes.
fn own_profiles() -> Vec<TerminalProfile> {
    let own = [
        ("claude", "Claude Code", "{{{prompt}}}"),
        ("codex", "Codex", "{{{prompt}}}"),
        ("opencode", "OpenCode", "--prompt={{{prompt}}}"),
        ("pi", "Pi", "{{{prompt}}}"),
    ];
    let own = own.map(|(id, name, arg)| TerminalProfile {
        id: id.into(),
        name: name.into(),
        command: id.into(),
        args: Some(vec![arg.into()]),
        icon: Some(id.into()),
        extra: Default::default(),
    });
    own.into()
}

fn profile(told: &TerminalProfile) -> Profile {
    Profile {
        id: told.id.clone(),
        name: told.name.clone(),
        command: told.command.clone(),
        args: told.args.clone().unwrap_or_default(),
        icon: told.icon.clone(),
    }
}

/// All profiles after a change, because a daemon takes only the whole list. What only the daemon
/// knows about one stays.
fn change_profiles(
    told: Option<Vec<TerminalProfile>>,
    change: ProfileChange,
) -> Option<Vec<TerminalProfile>> {
    let told = told.unwrap_or_else(own_profiles);
    let mut profiles: Vec<_> = told.iter().map(profile).collect();
    let new_id = || format!("profile_{}", uuid::Uuid::new_v4().simple());
    let all = change.apply(&mut profiles, new_id).then_some(profiles)?;
    let all = all.into_iter().map(|own| {
        let before = told.iter().find(|told| told.id == own.id);
        match before {
            Some(before) if profile(before) == own => before.clone(),
            before => TerminalProfile {
                id: own.id,
                name: own.name,
                command: own.command,
                args: Some(own.args).filter(|args| !args.is_empty()),
                icon: own.icon,
                extra: before.map(|told| told.extra.clone()).unwrap_or_default(),
            },
        }
    });
    Some(all.collect())
}

/// The first one is what a person chose. As in Paseo, the others that somebody wrote into the settings
/// stay behind it.
fn writers(model: Option<OwnModel>, config: &MutableDaemonConfig) -> Vec<Writer> {
    let Some(OwnModel { provider, model }) = model else {
        return vec![];
    };
    let first = Writer {
        provider,
        model: (!model.is_empty()).then_some(model),
        thinking_option_id: None,
        extra: Default::default(),
    };
    let told = config.metadata_generation.as_ref();
    let kept = told.and_then(|told| told.providers.as_deref());
    let others = kept.unwrap_or_default().iter().skip(1).cloned();
    std::iter::once(first).chain(others).collect()
}

/// None if this daemon doesn't know what should change, or nothing would.
fn patch(
    change: Change,
    has_groups: bool,
    config: &MutableDaemonConfig,
) -> Option<MutableDaemonConfigPatch> {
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
        Change::Resume(is_on) => MutableDaemonConfigPatch {
            resume_on_startup: Some(is_on),
            ..patch
        },
        Change::ResumePrompt(prompt) => MutableDaemonConfigPatch {
            resume_prompt: Some(prompt),
            ..patch
        },
        Change::ReleaseIdle(is_on) => MutableDaemonConfigPatch {
            idle_runtime_cleanup: Some(is_on),
            ..patch
        },
        Change::ArchiveMerged(is_on) => MutableDaemonConfigPatch {
            auto_archive_after_merge: Some(is_on),
            ..patch
        },
        Change::MetadataModel(model) => MutableDaemonConfigPatch {
            metadata_generation: Some(MutableDaemonConfigPatchMetadataGeneration {
                providers: Some(writers(model, config)),
                instructions: None,
                extra: Default::default(),
            }),
            ..patch
        },
        Change::MetadataInstructions(text) => MutableDaemonConfigPatch {
            metadata_generation: Some(MutableDaemonConfigPatchMetadataGeneration {
                providers: None,
                instructions: Some(text),
                extra: Default::default(),
            }),
            ..patch
        },
        Change::TerminalHooks(is_on) => MutableDaemonConfigPatch {
            enable_terminal_agent_hooks: Some(is_on),
            ..patch
        },
        Change::Provider(id, change) => return change_provider(config, id, change),
        Change::TerminalProfile(change) => {
            let profiles = change_profiles(config.terminal_profiles.clone(), change)?;
            MutableDaemonConfigPatch {
                terminal_profiles: Some(profiles),
                ..patch
            }
        }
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
    let written = client.change_daemon_config(move |config| patch(change, has_groups, config));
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

    fn restart(&self, closes_terminals: bool, cx: &App) -> Task<Result<(), String>> {
        host_lifecycle::restart(self.0.clone(), closes_terminals, cx)
    }

    fn update(&self, tell: Tell, cx: &App) -> Task<Result<String, String>> {
        host_lifecycle::update(self.0.clone(), tell, cx)
    }

    fn look_again(&self, provider: &str, cx: &App) -> Task<Result<(), String>> {
        let (client, provider) = (self.0.clone(), provider.to_owned());
        cx.spawn(async move |_| client.retry_provider("", provider).await.map_err(why))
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

    use paseo_settings::terminals::Draft;

    use super::*;

    fn read(config: Value) -> Tools {
        let config = serde_json::from_value(config).expect("settings of a daemon");
        settings(&config, None).tools
    }

    fn written(wanted: Change, has_groups: bool) -> Value {
        let config = json!({ "mcp": { "injectIntoAgents": false } });
        written_to(config, wanted, has_groups)
    }

    fn written_to(config: Value, wanted: Change, has_groups: bool) -> Value {
        let config = serde_json::from_value(config).expect("settings of a daemon");
        serde_json::to_value(patch(wanted, has_groups, &config)).expect("a patch")
    }

    #[test]
    fn a_daemon_is_told_only_what_changes_of_its_agents() {
        let written = |wanted| written(wanted, true);
        assert_eq!(
            written(Change::Resume(true)),
            json!({ "resumeOnStartup": true })
        );
        let prompt = Change::ResumePrompt("Go on.".into());
        assert_eq!(written(prompt), json!({ "resumePrompt": "Go on." }));
        assert_eq!(
            written(Change::ReleaseIdle(false)),
            json!({ "idleRuntimeCleanup": false })
        );
    }

    #[test]
    fn a_daemon_is_told_only_what_changes_of_a_provider() {
        let config = json!({
            "mcp": { "injectIntoAgents": false },
            "providers": { "pi": {
                "enabled": true, "shownModels": ["a"],
                "additionalModels": [{ "id": "a", "label": "A", "later": 1 }],
            } },
        });
        let written =
            |change| written_to(config.clone(), Change::Provider("pi".into(), change), true);
        let told = |patch: Value| json!({ "providers": { "pi": patch } });
        let off = written(ProviderChange::Turn(false));
        assert_eq!(off, told(json!({ "enabled": false })));
        let none = written(ProviderChange::Show(vec![]));
        assert_eq!(none, told(json!({ "shownModels": [] })));
        let both = json!({ "additionalModels": [
            { "id": "a", "label": "A", "later": 1 }, { "id": "b", "label": "b" },
        ] });
        assert_eq!(written(ProviderChange::AddModel("b".into())), told(both));
        assert_eq!(written(ProviderChange::AddModel("a".into())), Value::Null);
        let gone = written(ProviderChange::RemoveModel("a".into()));
        assert_eq!(gone, told(json!({ "additionalModels": [] })));
        assert_eq!(
            written(ProviderChange::RemoveModel("b".into())),
            Value::Null
        );
    }

    #[test]
    fn a_daemon_is_told_only_what_changes_of_its_workspaces() {
        let written = |wanted| written(wanted, true);
        let archive = json!({ "autoArchiveAfterMerge": true });
        assert_eq!(written(Change::ArchiveMerged(true)), archive);
        let short = Change::MetadataInstructions("Be brief.".into());
        let instructions = json!({ "metadataGeneration": { "instructions": "Be brief." } });
        assert_eq!(written(short), instructions);
    }

    #[test]
    fn a_chosen_model_takes_the_place_of_the_first() {
        let before = json!({ "mcp": { "injectIntoAgents": false }, "metadataGeneration": { "providers": [
            { "provider": "one", "model": "old" },
            { "provider": "two", "thinkingOptionId": "low" },
        ] } });
        let read: MutableDaemonConfig = serde_json::from_value(before.clone()).expect("a config");
        let shown = settings(&read, None)
            .metadata
            .and_then(|metadata| metadata.model);
        let own = |provider: &str, model: &str| OwnModel {
            provider: provider.into(),
            model: model.into(),
        };
        assert_eq!(shown, Some(own("one", "old")));
        let written = |model| written_to(before.clone(), Change::MetadataModel(model), true);
        let told = |providers: Value| json!({ "metadataGeneration": { "providers": providers } });
        assert_eq!(written(None), told(json!([])));
        assert_eq!(
            written(Some(own("three", ""))),
            told(
                json!([{ "provider": "three" }, { "provider": "two", "thinkingOptionId": "low" }])
            )
        );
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

    #[test]
    fn the_first_change_of_a_profile_writes_all_of_paseos_own() {
        let mcp = json!({ "injectIntoAgents": false });
        let remove = |id: &str| Change::TerminalProfile(ProfileChange::Remove(id.into()));
        let config = json!({ "mcp": mcp });
        let left = written_to(config, remove("pi"), true);
        let ids = left["terminalProfiles"].as_array().expect("a list");
        let ids: Vec<_> = ids.iter().map(|profile| &profile["id"]).collect();
        assert_eq!(ids, ["claude", "codex", "opencode"]);
        // Nobody has any.
        let config = json!({ "mcp": mcp, "terminalProfiles": [] });
        assert_eq!(written_to(config, remove("pi"), true), Value::Null);
    }

    #[test]
    fn a_changed_profile_keeps_what_the_app_does_not_know() {
        let told = json!([
            { "id": "a", "name": "A", "command": "a", "args": [], "icon": "pi", "later": 1 },
            { "id": "b", "name": "B", "command": "b", "args": [], "later": 2 },
        ]);
        let config = json!({
            "mcp": { "injectIntoAgents": false }, "terminalProfiles": told,
        });
        let draft = Draft {
            name: "C".into(),
            command: "c".into(),
            args: String::new(),
        };
        let edit = Change::TerminalProfile(ProfileChange::Edit("a".into(), draft));
        let all = json!([
            { "id": "a", "name": "C", "command": "c", "icon": "pi", "later": 1 },
            { "id": "b", "name": "B", "command": "b", "args": [], "later": 2 },
        ]);
        let written = written_to(config, edit, true);
        assert_eq!(written, json!({ "terminalProfiles": all }));
    }
}
