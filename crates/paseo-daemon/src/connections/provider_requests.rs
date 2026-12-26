//! What the providers offer, in the form that clients read.

use std::sync::Arc;

use indexmap::IndexMap;
use paseo_core::agents::{Catalog, Command, CommandKind, Config, Model, Setting, Thinking};
use paseo_protocol::{
    AgentFeatureSelectOptionsItem, CompactProviderSnapshot, CompactProviderSnapshotEntry,
    CompactProviderSnapshotModel, GetProvidersSnapshotRequestMessage,
    GetProvidersSnapshotResponseMessage, GetProvidersSnapshotResponseMessagePayload,
    ListAvailableProvidersRequestMessage, ListAvailableProvidersResponse,
    ListAvailableProvidersResponsePayload, ListAvailableProvidersResponsePayloadProvidersItem,
    ListCommandsRequest, ListCommandsResponse, ListCommandsResponsePayload,
    ListCommandsResponsePayloadCommandsItem, ListCommandsResponsePayloadCommandsItemKind,
    ListProviderFeaturesRequestMessage, ListProviderFeaturesRequestMessageDraftConfig,
    ListProviderFeaturesResponseMessage, ListProviderFeaturesResponseMessagePayload,
    ListProviderModelsRequestMessage, ListProviderModelsResponseMessage,
    ListProviderModelsResponseMessagePayload, ListProviderModesRequestMessage,
    ListProviderModesResponseMessage, ListProviderModesResponseMessagePayload, Number,
    ProviderControlsListRequestMessage, ProviderControlsListResponseMessage,
    ProviderControlsListResponseMessagePayload, ProviderDiagnosticRequestMessage,
    ProviderDiagnosticResponseMessage, ProviderDiagnosticResponseMessagePayload,
    ProviderInstallation, ProviderInstallationInspectRequestMessage,
    ProviderInstallationInspectResponseMessage, ProviderInstallationInspectResponseMessagePayload,
    ProviderInstallationInspection, ProviderInstallationInspectionError,
    ProviderInstallationInspectionInstalled, ProviderInstallationInspectionNotInstalled,
    ProviderSnapshotEntry, ProviderSnapshotEntryModelsItem, ProviderSnapshotEntrySource,
    ProviderSnapshotEntryStatus, ProviderSnapshotThinkingSet, ProvidersSnapshotUpdateMessage,
    ProvidersSnapshotUpdateMessagePayload, RefreshProvidersSnapshotRequestMessage,
    RefreshProvidersSnapshotResponseMessage, RefreshProvidersSnapshotResponseMessagePayload,
    SessionOutboundMessage,
};
use serde_json::{Map, Value, json};

use super::agent_requests::options;
use super::describe_agent::same_form;
use super::{Daemon, describe_agent};
use crate::adapters::storage::digest;
use crate::agents::AgentError;
use crate::catalogs::{Entry, Offer, Offered};
use crate::installations;
use crate::providers::Installation;

/// How a client wants its answers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Form {
    /// Lists of providers without what it has already, and without repeating the thinking levels.
    pub compact: bool,
    /// Lists of providers with the times apart from the content, so that the content's hash stays the same.
    pub references: bool,
    /// Hears first what archiving a workspace would stop, and then asks again.
    pub warnings: bool,
    /// Knows agents in the background, and does not open a tab for each of them.
    pub background: bool,
    /// Knows workspaces without a project.
    pub projectless: bool,
    /// Takes the screen of a terminal in pieces.
    pub replays: bool,
    /// Knows that a message from an agent can join the turn of another one.
    pub steers: bool,
    /// Knows these kinds of rows in a conversation.
    pub rows: Rows,
    /// Knows that a conversation can lose its end.
    pub rewinds: bool,
    /// Reads a conversation again when its numbering is a new one.
    pub replacements: bool,
    /// Knows this much about the helpers that providers start.
    pub subagents: SubagentForm,
    /// Follows the setup of one workspace, and gets no other news of that kind.
    pub setups: bool,
    /// Knows that a setup can wait until the user allows it.
    pub blocked_setups: bool,
    /// Is from before version 0.8, when subscriptions had no names yet.
    pub old: Option<Old>,
}

/// The kinds of rows that not every client knows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rows {
    pub notifications: bool,
    pub plugins: bool,
    pub provider_switches: bool,
}

/// What a client knows about the helpers that providers start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SubagentForm {
    /// What they say.
    pub conversations: bool,
    /// That they can be put away. Other clients hear that such a helper is gone.
    pub archive: bool,
}

/// What an old client says about news. Without this, it gets news that it did not ask for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Old {
    /// Asks for the events that it wants.
    pub asks_for_events: bool,
    /// Asks for the conversations that it wants.
    pub asks_for_conversations: bool,
    pub knows_projects: bool,
    /// Knows the helpers that providers start.
    pub knows_subagents: bool,
}

pub fn list(
    daemon: &Daemon,
    request: GetProvidersSnapshotRequestMessage,
    form: Form,
) -> SessionOutboundMessage {
    let cwd = folder(daemon, request.cwd.as_deref());
    let entries = daemon.agents.catalogs().now(&cwd);
    let list = List::new(entries, form);
    let known = list.hash.as_deref().is_some_and(|hash| {
        let mut known = request.known_hashes.iter().flatten();
        request.if_none_match.as_deref() == Some(hash) || known.any(|known| known == hash)
    });
    let payload = GetProvidersSnapshotResponseMessagePayload {
        cwd,
        entries: list.entries,
        compact_snapshot: list.compact.filter(|_| !known),
        snapshot_hash: list.hash,
        fetched_at: list.times,
        not_modified: known.then_some(true),
        generated_at: now(),
        request_id: request.request_id,
    };
    SessionOutboundMessage::GetProvidersSnapshotResponse(Box::new(
        GetProvidersSnapshotResponseMessage {
            r#type: Default::default(),
            payload,
        },
    ))
}

/// The folder that a request is about. `None` if it is about none.
fn folder(daemon: &Daemon, cwd: Option<&str>) -> Option<String> {
    let cwd = cwd.map(str::trim).filter(|cwd| !cwd.is_empty());
    cwd.map(|cwd| daemon.workspaces.absolute(cwd))
}

/// Asks the providers again, and answers when all of them did.
pub async fn refresh(
    daemon: &Daemon,
    request: RefreshProvidersSnapshotRequestMessage,
) -> SessionOutboundMessage {
    let cwd = folder(daemon, request.cwd.as_deref());
    let catalogs = daemon.agents.catalogs();
    catalogs.refresh(&cwd, request.providers).await;
    SessionOutboundMessage::RefreshProvidersSnapshotResponse(Box::new(
        RefreshProvidersSnapshotResponseMessage {
            r#type: Default::default(),
            payload: RefreshProvidersSnapshotResponseMessagePayload {
                request_id: request.request_id,
                acknowledged: true,
            },
        },
    ))
}

/// Whether a provider's program is installed, and where people learn how to do that.
pub async fn inspect(
    daemon: &Daemon,
    request: ProviderInstallationInspectRequestMessage,
) -> SessionOutboundMessage {
    let again = request.refresh == Some(true);
    if again {
        daemon.installations.forget_presence(&request.provider);
    }
    let catalogs = daemon.agents.catalogs();
    let look = daemon
        .installations
        .inspect(catalogs, &request.provider, again);
    let (found, error) = match look.await {
        Ok(found) => (found, None),
        Err(error) => (None, Some(error)),
    };
    let installation = found.map(|(found, look)| ProviderInstallation {
        install_url: Some(found.pages.install.into()),
        update_url: found.pages.update.map(Into::into),
        inspection: Some(match look {
            Ok(Installation::Present { version }) => ProviderInstallationInspection::Installed(
                Box::new(ProviderInstallationInspectionInstalled {
                    status: Default::default(),
                    version,
                }),
            ),
            Ok(Installation::Missing) => ProviderInstallationInspection::NotInstalled(Box::new(
                ProviderInstallationInspectionNotInstalled {
                    status: Default::default(),
                },
            )),
            Err(message) => ProviderInstallationInspection::Error(Box::new(
                ProviderInstallationInspectionError {
                    status: Default::default(),
                    message,
                },
            )),
        }),
        can_update: found.can_update.then_some(true),
    });
    SessionOutboundMessage::ProviderInstallationInspectResponse(Box::new(
        ProviderInstallationInspectResponseMessage {
            r#type: Default::default(),
            payload: ProviderInstallationInspectResponseMessagePayload {
                provider: request.provider,
                installation,
                error,
                request_id: request.request_id,
            },
        },
    ))
}

/// A text about a provider for people who look for a fault.
pub async fn report(
    daemon: &Daemon,
    request: ProviderDiagnosticRequestMessage,
) -> SessionOutboundMessage {
    let diagnostic = installations::report(daemon.agents.catalogs(), &request.provider).await;
    SessionOutboundMessage::ProviderDiagnosticResponse(Box::new(
        ProviderDiagnosticResponseMessage {
            r#type: Default::default(),
            payload: ProviderDiagnosticResponseMessagePayload {
                provider: request.provider,
                diagnostic,
                request_id: request.request_id,
            },
        },
    ))
}

/// Tells a client that a list changed. If it takes references, it asks for the list itself.
pub fn changed(offer: &Offer, form: Form, subscription: Option<String>) -> SessionOutboundMessage {
    let list = List::new(offer.entries.clone(), form);
    SessionOutboundMessage::ProvidersSnapshotUpdate(Box::new(ProvidersSnapshotUpdateMessage {
        r#type: Default::default(),
        payload: ProvidersSnapshotUpdateMessagePayload {
            subscription_id: subscription,
            cwd: offer.cwd.clone(),
            entries: list.entries,
            compact_snapshot: list.compact.filter(|_| !form.references),
            snapshot_hash: list.hash,
            fetched_at: list.times,
            generated_at: now(),
        },
    }))
}

/// What a provider offers and since when, or why there is nothing to choose from.
async fn read(
    daemon: &Daemon,
    id: &str,
    cwd: Option<&str>,
) -> Result<(Arc<Catalog>, String), String> {
    let catalogs = daemon.agents.catalogs();
    let entry = catalogs.one(&folder(daemon, cwd), id).await;
    let entry = entry.ok_or_else(|| format!("Unknown provider: {id}"))?;
    match entry.offered {
        _ if entry.about.disabled => Err(format!("Provider {id} is disabled")),
        Offered::Ready { catalog, at } => Ok((catalog, at)),
        Offered::Broken(error) => Err(error),
        Offered::Loading | Offered::Missing => Err(format!("Provider {id} is not available")),
    }
}

/// The models that a new agent can choose.
pub async fn models(
    daemon: &Daemon,
    request: ListProviderModelsRequestMessage,
) -> SessionOutboundMessage {
    let found = read(daemon, &request.provider, request.cwd.as_deref()).await;
    let (models, at, error) = match found {
        Ok((catalog, at)) => {
            let models = catalog.models.iter().filter(|model| !model.retired);
            let models = models.map(|one| model(&request.provider, one.clone()));
            (Some(models.collect()), at, None)
        }
        Err(error) => (None, now(), Some(error)),
    };
    SessionOutboundMessage::ListProviderModelsResponse(Box::new(
        ListProviderModelsResponseMessage {
            r#type: Default::default(),
            payload: ListProviderModelsResponseMessagePayload {
                provider: request.provider,
                models,
                error: Some(error),
                fetched_at: at,
                request_id: request.request_id,
            },
        },
    ))
}

pub async fn modes(
    daemon: &Daemon,
    request: ListProviderModesRequestMessage,
) -> SessionOutboundMessage {
    let found = read(daemon, &request.provider, request.cwd.as_deref()).await;
    let (modes, at, error) = match found {
        Ok((catalog, at)) => {
            let modes = catalog.modes.iter().map(describe_agent::mode);
            (Some(modes.collect()), at, None)
        }
        Err(error) => (None, now(), Some(error)),
    };
    SessionOutboundMessage::ListProviderModesResponse(Box::new(ListProviderModesResponseMessage {
        r#type: Default::default(),
        payload: ListProviderModesResponseMessagePayload {
            provider: request.provider,
            modes,
            error: Some(error),
            fetched_at: at,
            request_id: request.request_id,
        },
    }))
}

/// What a message can begin with, for an agent or for one that is still being set up.
pub async fn commands(daemon: &Daemon, request: ListCommandsRequest) -> SessionOutboundMessage {
    let id = &request.agent_id;
    let found = match (daemon.agents.commands(id).await, request.draft_config) {
        (Err(AgentError::NotFound(_)), Some(draft)) => draft_commands(daemon, draft).await,
        (found, _) => found.map_err(|error| error.to_string()).and_then(|found| {
            found.ok_or_else(|| "Agent does not support listing commands".to_owned())
        }),
    };
    let (commands, error) = match found {
        Ok(commands) => (commands.into_iter().map(command).collect(), None),
        Err(error) => (vec![], Some(error)),
    };
    SessionOutboundMessage::ListCommandsResponse(Box::new(ListCommandsResponse {
        r#type: Default::default(),
        payload: ListCommandsResponsePayload {
            agent_id: request.agent_id,
            commands,
            error,
            request_id: request.request_id,
        },
    }))
}

/// What the user can set for an agent that is still being set up.
pub async fn controls(
    daemon: &Daemon,
    request: ProviderControlsListRequestMessage,
) -> SessionOutboundMessage {
    let at = now();
    let provider = request.draft_config.provider.clone();
    let (controls, options, error) = match draft_settings(daemon, request.draft_config).await {
        Ok((settings, options)) => {
            let settings = settings.iter().filter_map(|one| same_form(one).ok());
            (Some(settings.collect()), Some(options), None)
        }
        Err(error) => (None, None, Some(error)),
    };
    SessionOutboundMessage::ProviderControlsListResponse(Box::new(
        ProviderControlsListResponseMessage {
            r#type: Default::default(),
            payload: ProviderControlsListResponseMessagePayload {
                provider,
                controls,
                options: options.map(|options| options.into_iter().collect()),
                error: Some(error),
                fetched_at: at,
                request_id: request.request_id,
            },
        },
    ))
}

/// The same in the form that older clients read.
pub async fn features(
    daemon: &Daemon,
    request: ListProviderFeaturesRequestMessage,
) -> SessionOutboundMessage {
    let at = now();
    let provider = request.draft_config.provider.clone();
    let (features, error) = match draft_settings(daemon, request.draft_config).await {
        Ok((settings, options)) => (Some(describe_agent::features(&settings, &options)), None),
        Err(error) => (None, Some(error)),
    };
    SessionOutboundMessage::ListProviderFeaturesResponse(Box::new(
        ListProviderFeaturesResponseMessage {
            r#type: Default::default(),
            payload: ListProviderFeaturesResponseMessagePayload {
                provider,
                features,
                error: Some(error),
                fetched_at: at,
                request_id: request.request_id,
            },
        },
    ))
}

async fn draft_settings(
    daemon: &Daemon,
    draft: ListProviderFeaturesRequestMessageDraftConfig,
) -> Result<(Vec<Setting>, Map<String, Value>), String> {
    let model = draft.model.filter(|model| !model.trim().is_empty());
    let has_model = model.is_some();
    let config = Config {
        model,
        mode: draft.mode_id.filter(|mode| !mode.is_empty()),
        thinking: draft.thinking_option_id.filter(|level| !level.is_empty()),
        provider_options: options(draft.feature_values, draft.provider_options),
        ..Config::default()
    };
    let provider = &draft.provider;
    let cwd = daemon.workspaces.absolute(&draft.cwd);
    let found = daemon.agents.settings_before(provider, cwd, config).await;
    // Some providers know nothing before a model is chosen, and are then not looked for.
    let found = match found {
        Err(error @ (AgentError::NoFolder(_) | AgentError::NotAFolder(_))) => {
            return Err(error.to_string());
        }
        Ok(nothing) if !has_model && nothing.0.is_empty() => return Ok(nothing),
        found => found,
    };
    let catalogs = daemon.agents.catalogs();
    daemon.installations.need(catalogs, provider).await?;
    found.map_err(|error| error.to_string())
}

/// The providers that are switched on, and whether their programs are installed.
pub async fn available(
    daemon: &Daemon,
    request: ListAvailableProvidersRequestMessage,
) -> SessionOutboundMessage {
    let at = now();
    let found = daemon
        .installations
        .present(daemon.agents.catalogs(), false);
    let providers =
        found
            .await
            .into_iter()
            .map(|found| ListAvailableProvidersResponsePayloadProvidersItem {
                provider: found.provider,
                available: found.is_there == Ok(true),
                error: Some(found.is_there.err()),
            });
    SessionOutboundMessage::ListAvailableProvidersResponse(Box::new(
        ListAvailableProvidersResponse {
            r#type: Default::default(),
            payload: ListAvailableProvidersResponsePayload {
                providers: providers.collect(),
                error: Some(None),
                fetched_at: at,
                request_id: request.request_id,
            },
        },
    ))
}

async fn draft_commands(
    daemon: &Daemon,
    draft: ListProviderFeaturesRequestMessageDraftConfig,
) -> Result<Vec<Command>, String> {
    let model = draft.model.filter(|model| !model.trim().is_empty());
    if model.is_none() {
        return Ok(vec![]);
    }
    let config = Config {
        model,
        mode: draft.mode_id.filter(|mode| !mode.is_empty()),
        thinking: draft.thinking_option_id.filter(|level| !level.is_empty()),
        ..Config::default()
    };
    let provider = &draft.provider;
    let cwd = daemon.workspaces.absolute(&draft.cwd);
    let found = daemon.agents.commands_before(provider, cwd, config).await;
    let found = found.map_err(|error| error.to_string())?;
    found.ok_or_else(|| format!("Provider '{provider}' does not support listing commands"))
}

fn command(command: Command) -> ListCommandsResponsePayloadCommandsItem {
    ListCommandsResponsePayloadCommandsItem {
        name: command.name,
        description: command.description,
        argument_hint: command.argument_hint,
        kind: command.kind.map(|kind| match kind {
            CommandKind::Command => ListCommandsResponsePayloadCommandsItemKind::Command,
            CommandKind::Skill => ListCommandsResponsePayloadCommandsItemKind::Skill,
        }),
    }
}

fn now() -> String {
    format!("{:.3}", jiff::Timestamp::now())
}

/// A list of providers in the form that a client wants.
struct List {
    entries: Vec<ProviderSnapshotEntry>,
    compact: Option<CompactProviderSnapshot>,
    /// Names the content.
    hash: Option<String>,
    times: Option<IndexMap<String, String>>,
}

impl List {
    fn new(entries: Vec<Entry>, form: Form) -> Self {
        let mut entries: Vec<_> = entries.into_iter().map(entry).collect();
        if !form.compact {
            return Self {
                entries,
                compact: None,
                hash: None,
                times: None,
            };
        }
        let times = form.references.then(|| {
            let times = entries.iter_mut().filter_map(|entry| {
                let at = entry.fetched_at.take()?;
                Some((entry.provider.clone(), at))
            });
            times.collect()
        });
        let hash = digest(&json!([
            "paseo.providers-snapshot/1",
            form.references,
            entries
        ]));
        Self {
            entries: vec![],
            compact: Some(compact(entries)),
            hash: Some(hash),
            times,
        }
    }
}

fn entry(entry: Entry) -> ProviderSnapshotEntry {
    let Entry {
        provider,
        about,
        offered,
    } = entry;
    let (status, ready, error) = match offered {
        Offered::Loading => (ProviderSnapshotEntryStatus::Loading, None, None),
        Offered::Missing => (ProviderSnapshotEntryStatus::Unavailable, None, None),
        Offered::Broken(error) => (ProviderSnapshotEntryStatus::Error, None, Some(error)),
        Offered::Ready { catalog, at } => (
            ProviderSnapshotEntryStatus::Ready,
            Some((catalog, at)),
            None,
        ),
    };
    let (catalog, fetched_at) = ready.unzip();
    let catalog = catalog.as_deref();
    let models = catalog.map(|catalog| catalog.models.iter().cloned());
    ProviderSnapshotEntry {
        models: models.map(|models| models.map(|one| model(&provider, one)).collect()),
        modes: catalog.map(|catalog| catalog.modes.iter().map(describe_agent::mode).collect()),
        provider,
        status,
        enabled: Some(!about.disabled),
        source: Some(if about.custom {
            ProviderSnapshotEntrySource::Custom
        } else {
            ProviderSnapshotEntrySource::Builtin
        }),
        error,
        fetched_at,
        label: Some(about.label),
        description: Some(about.description),
        icon_svg: about.icon,
        docs_url: about.docs,
        default_mode_id: Some(about.default_mode),
        launch_wrap: None,
        shown_models: Some(about.shown_models).filter(|models| !models.is_empty()),
    }
}

pub fn model(provider: &str, model: Model) -> ProviderSnapshotEntryModelsItem {
    let level = |level: Thinking| AgentFeatureSelectOptionsItem {
        is_default: level.default,
        id: level.id,
        label: level.label,
        description: level.description,
        metadata: Some(level.metadata.into_iter().collect::<IndexMap<_, _>>())
            .filter(|metadata| !metadata.is_empty()),
    };
    let levels: Vec<_> = model.thinking.into_iter().map(level).collect();
    ProviderSnapshotEntryModelsItem {
        provider: provider.into(),
        id: model.id,
        aliases: Some(model.aliases).filter(|names| !names.is_empty()),
        is_selectable: model.retired.then_some(false),
        label: model.label,
        description: model.description,
        is_default: model.default,
        metadata: Some(model.metadata.into_iter().collect::<IndexMap<_, _>>())
            .filter(|metadata| !metadata.is_empty()),
        context_window_max_tokens: model.context_window.map(|size| Number::from(size as f64)),
        thinking_options: Some(levels).filter(|levels| !levels.is_empty()),
        default_thinking_option_id: model.default_thinking,
        legacy: model.older.then_some(true),
    }
}

/// Names each set of thinking levels once, because most models of a provider share one.
fn compact(entries: Vec<ProviderSnapshotEntry>) -> CompactProviderSnapshot {
    let mut sets: Vec<ProviderSnapshotThinkingSet> = vec![];
    let mut model = |model: ProviderSnapshotEntryModelsItem| {
        let mut default = model.default_thinking_option_id;
        let set = model.thinking_options.map(|options| {
            let set = ProviderSnapshotThinkingSet {
                options,
                default_option_id: default.take(),
            };
            let known = sets.iter().position(|known| *known == set);
            known.unwrap_or_else(|| {
                sets.push(set);
                sets.len() - 1
            })
        });
        CompactProviderSnapshotModel {
            id: model.id,
            aliases: model.aliases,
            is_selectable: model.is_selectable,
            label: model.label,
            description: model.description,
            is_default: model.is_default,
            metadata: model.metadata,
            context_window_max_tokens: model.context_window_max_tokens,
            default_thinking_option_id: default,
            legacy: model.legacy,
            thinking_set: set.and_then(|set| i64::try_from(set).ok()),
        }
    };
    let entries = entries
        .into_iter()
        .map(|entry| CompactProviderSnapshotEntry {
            provider: entry.provider,
            status: entry.status,
            enabled: entry.enabled,
            source: entry.source,
            error: entry.error,
            modes: entry.modes,
            fetched_at: entry.fetched_at,
            label: entry.label,
            description: entry.description,
            icon_svg: entry.icon_svg,
            docs_url: entry.docs_url,
            default_mode_id: entry.default_mode_id,
            launch_wrap: entry.launch_wrap,
            shown_models: entry.shown_models,
            models: entry
                .models
                .map(|models| models.into_iter().map(&mut model).collect()),
        })
        .collect();
    CompactProviderSnapshot {
        entries,
        thinking_sets: sets,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::mock::Mock;
    use crate::providers::Provider;
    use paseo_core::agents::About;

    #[tokio::test]
    async fn each_set_of_levels_is_named_once() {
        let mock = Mock::default();
        let catalog = Arc::new(mock.catalog("/").await.unwrap().unwrap());
        let entry = |at: &str| Entry {
            provider: "mock".into(),
            about: mock.about(),
            offered: Offered::Ready {
                catalog: catalog.clone(),
                at: at.into(),
            },
        };
        let form = Form {
            compact: true,
            references: true,
            ..Form::default()
        };
        let list = List::new(vec![entry("now")], form);
        let snapshot = list.compact.unwrap();
        assert_eq!(snapshot.thinking_sets.len(), 2);
        let models = snapshot.entries[0].models.as_ref().unwrap();
        assert_eq!(
            (models[0].thinking_set, models[1].thinking_set),
            (Some(0), None)
        );
        assert!(list.times.unwrap().contains_key("mock"));
        assert_eq!(List::new(vec![entry("later")], form).hash, list.hash);
    }

    #[test]
    fn a_provider_that_is_missing_or_broken_is_still_listed() {
        let entry = |offered| {
            entry(Entry {
                provider: "x".into(),
                about: About::default(),
                offered,
            })
        };
        assert_eq!(
            entry(Offered::Loading).status,
            ProviderSnapshotEntryStatus::Loading
        );
        let missing = entry(Offered::Missing);
        assert_eq!(missing.status, ProviderSnapshotEntryStatus::Unavailable);
        let broken = entry(Offered::Broken("odd".into()));
        assert_eq!(broken.status, ProviderSnapshotEntryStatus::Error);
        assert_eq!(
            (broken.error.as_deref(), broken.models),
            (Some("odd"), None)
        );
    }
}
