//! What the providers offer, in the form that clients read.

use futures_util::future::join_all;
use indexmap::IndexMap;
use paseo_core::agents::{About, Catalog, Command, CommandKind, Config, Model, Thinking};
use paseo_protocol::{
    AgentFeatureSelectOptionsItem, CompactProviderSnapshot, CompactProviderSnapshotEntry,
    CompactProviderSnapshotModel, GetProvidersSnapshotRequestMessage,
    GetProvidersSnapshotResponseMessage, GetProvidersSnapshotResponseMessagePayload,
    ListCommandsRequest, ListCommandsResponse, ListCommandsResponsePayload,
    ListCommandsResponsePayloadCommandsItem, ListCommandsResponsePayloadCommandsItemKind,
    ListProviderFeaturesRequestMessageDraftConfig, ListProviderModelsRequestMessage,
    ListProviderModelsResponseMessage, ListProviderModelsResponseMessagePayload,
    ListProviderModesRequestMessage, ListProviderModesResponseMessage,
    ListProviderModesResponseMessagePayload, Number, ProviderSnapshotEntry,
    ProviderSnapshotEntryModelsItem, ProviderSnapshotEntrySource, ProviderSnapshotEntryStatus,
    ProviderSnapshotThinkingSet, SessionOutboundMessage,
};
use serde_json::json;

use super::{Daemon, describe_agent};
use crate::adapters::storage::digest;
use crate::agents::AgentError;
use crate::providers::{Provider, ProviderError};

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
    /// Knows these kinds of rows in a conversation.
    pub rows: Rows,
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

/// What an old client says about news. Without this, it gets news that it did not ask for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Old {
    /// Asks for the events that it wants.
    pub asks_for_events: bool,
    /// Asks for the conversations that it wants.
    pub asks_for_conversations: bool,
    pub knows_projects: bool,
}

pub async fn list(
    daemon: &Daemon,
    request: GetProvidersSnapshotRequestMessage,
    form: Form,
) -> SessionOutboundMessage {
    let asked = request.cwd.as_deref().map(str::trim);
    let cwd = asked
        .filter(|cwd| !cwd.is_empty())
        .map(|cwd| daemon.workspaces.absolute(cwd));
    let folder = cwd
        .clone()
        .unwrap_or_else(|| daemon.workspaces.absolute("~"));
    let providers = daemon.agents.providers();
    let found = providers.iter().map(|(id, provider)| {
        let folder = &folder;
        async move { ask(id, &**provider, folder).await }
    });
    let entries = join_all(found).await;
    let mut payload = GetProvidersSnapshotResponseMessagePayload {
        cwd,
        entries: vec![],
        compact_snapshot: None,
        snapshot_hash: None,
        fetched_at: None,
        not_modified: None,
        generated_at: now(),
        request_id: request.request_id,
    };
    if form.compact {
        shorten(&mut payload, entries, form, |hash| {
            request.if_none_match.as_deref() == Some(hash)
                || request
                    .known_hashes
                    .iter()
                    .flatten()
                    .any(|known| known == hash)
        });
    } else {
        payload.entries = entries;
    }
    SessionOutboundMessage::GetProvidersSnapshotResponse(Box::new(
        GetProvidersSnapshotResponseMessage {
            r#type: Default::default(),
            payload,
        },
    ))
}

/// One provider's entry, or why there is none to choose from.
async fn read(
    daemon: &Daemon,
    id: &str,
    cwd: Option<&str>,
) -> Result<ProviderSnapshotEntry, String> {
    let providers = daemon.agents.providers();
    let provider = providers.get(id);
    let provider = provider.ok_or_else(|| format!("Unknown provider: {id}"))?;
    let cwd = cwd.map(str::trim).filter(|cwd| !cwd.is_empty());
    let folder = daemon.workspaces.absolute(cwd.unwrap_or("~"));
    let entry = ask(id, &**provider, &folder).await;
    if entry.enabled == Some(false) {
        return Err(format!("Provider {id} is disabled"));
    }
    match entry.status {
        ProviderSnapshotEntryStatus::Ready => Ok(entry),
        ProviderSnapshotEntryStatus::Error => Err(entry.error.unwrap_or_default()),
        _ => Err(format!("Provider {id} is not available")),
    }
}

/// The models that a new agent can choose.
pub async fn models(
    daemon: &Daemon,
    request: ListProviderModelsRequestMessage,
) -> SessionOutboundMessage {
    let found = read(daemon, &request.provider, request.cwd.as_deref()).await;
    let (models, error) = match found {
        Ok(entry) => (entry.models, None),
        Err(error) => (None, Some(error)),
    };
    let models = models.map(|mut models| {
        models.retain(|model| model.is_selectable != Some(false));
        models
    });
    SessionOutboundMessage::ListProviderModelsResponse(Box::new(
        ListProviderModelsResponseMessage {
            r#type: Default::default(),
            payload: ListProviderModelsResponseMessagePayload {
                provider: request.provider,
                models,
                error: Some(error),
                fetched_at: now(),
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
    let (modes, error) = match found {
        Ok(entry) => (entry.modes, None),
        Err(error) => (None, Some(error)),
    };
    SessionOutboundMessage::ListProviderModesResponse(Box::new(ListProviderModesResponseMessage {
        r#type: Default::default(),
        payload: ListProviderModesResponseMessagePayload {
            provider: request.provider,
            modes,
            error: Some(error),
            fetched_at: now(),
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

fn shorten(
    payload: &mut GetProvidersSnapshotResponseMessagePayload,
    mut entries: Vec<ProviderSnapshotEntry>,
    form: Form,
    known: impl Fn(&str) -> bool,
) {
    if form.references {
        let mut times = IndexMap::new();
        for entry in &mut entries {
            if let Some(at) = entry.fetched_at.take() {
                times.insert(entry.provider.clone(), at);
            }
        }
        payload.fetched_at = Some(times);
    }
    let hash = digest(&json!([
        "paseo.providers-snapshot/1",
        form.references,
        entries
    ]));
    if known(&hash) {
        payload.not_modified = Some(true);
    } else {
        payload.compact_snapshot = Some(compact(entries));
    }
    payload.snapshot_hash = Some(hash);
}

async fn ask(id: &str, provider: &dyn Provider, folder: &str) -> ProviderSnapshotEntry {
    let about = provider.about();
    let catalog = if about.disabled {
        Ok(None)
    } else {
        provider.catalog(folder).await
    };
    entry(id, about, catalog)
}

fn entry(
    id: &str,
    about: About,
    catalog: Result<Option<Catalog>, ProviderError>,
) -> ProviderSnapshotEntry {
    let (status, catalog, error) = match catalog {
        Ok(Some(catalog)) => (ProviderSnapshotEntryStatus::Ready, Some(catalog), None),
        Ok(None) => (ProviderSnapshotEntryStatus::Unavailable, None, None),
        Err(error) => (ProviderSnapshotEntryStatus::Error, None, Some(error.0)),
    };
    let (models, modes) = catalog.map(|found| (found.models, found.modes)).unzip();
    ProviderSnapshotEntry {
        provider: id.into(),
        status,
        enabled: Some(!about.disabled),
        source: Some(if about.custom {
            ProviderSnapshotEntrySource::Custom
        } else {
            ProviderSnapshotEntrySource::Builtin
        }),
        error,
        fetched_at: models.as_ref().map(|_| now()),
        models: models.map(|models| models.into_iter().map(|one| model(id, one)).collect()),
        modes: modes.map(|modes| modes.iter().map(describe_agent::mode).collect()),
        label: Some(about.label),
        description: Some(about.description),
        icon_svg: None,
        docs_url: about.docs,
        default_mode_id: Some(about.default_mode),
        launch_wrap: None,
        shown_models: Some(about.shown_models).filter(|models| !models.is_empty()),
    }
}

fn model(provider: &str, model: Model) -> ProviderSnapshotEntryModelsItem {
    let default = model.default_thinking.clone();
    let level = |level: Thinking| AgentFeatureSelectOptionsItem {
        is_default: (Some(&level.id) == default.as_ref()).then_some(true),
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
        is_default: model.default.then_some(true),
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

    async fn payload(known: &str) -> GetProvidersSnapshotResponseMessagePayload {
        let entries = vec![entry("mock", Mock.about(), Mock.catalog("/").await)];
        let mut payload = GetProvidersSnapshotResponseMessagePayload {
            cwd: None,
            entries: vec![],
            compact_snapshot: None,
            snapshot_hash: None,
            fetched_at: None,
            not_modified: None,
            generated_at: String::new(),
            request_id: String::new(),
        };
        let form = Form {
            compact: true,
            references: true,
            ..Form::default()
        };
        shorten(&mut payload, entries, form, |hash| hash == known);
        payload
    }

    #[tokio::test]
    async fn a_client_gets_the_list_once_and_each_set_of_levels_once() {
        let first = payload("").await;
        let snapshot = first.compact_snapshot.unwrap();
        assert_eq!(snapshot.thinking_sets.len(), 2);
        let models = snapshot.entries[0].models.as_ref().unwrap();
        assert_eq!(
            (models[0].thinking_set, models[1].thinking_set),
            (Some(0), None)
        );
        assert!(first.fetched_at.unwrap().contains_key("mock"));
        let again = payload(&first.snapshot_hash.unwrap()).await;
        assert_eq!(again.not_modified, Some(true));
        assert!(again.compact_snapshot.is_none());
    }

    #[test]
    fn a_provider_that_is_missing_or_broken_is_still_listed() {
        let missing = entry("x", Default::default(), Ok(None));
        assert_eq!(missing.status, ProviderSnapshotEntryStatus::Unavailable);
        let broken = entry("x", Default::default(), Err(ProviderError("odd".into())));
        assert_eq!(broken.status, ProviderSnapshotEntryStatus::Error);
        assert_eq!(
            (broken.error.as_deref(), broken.models),
            (Some("odd"), None)
        );
    }
}
