//! Goes on with conversations that a provider has from before.

use std::collections::HashSet;
use std::sync::Arc;

use futures_util::future::join_all;
use paseo_core::agents::letters::shown;
use paseo_core::agents::{Config, Earlier, Session, Visibility, title_from};
use paseo_core::timeline::Item;
use serde_json::{Map, Value};
use tokio::sync::MutexGuard;
use uuid::Uuid;

use super::live::{Away, Live};
use super::subagents::keep_subagents;
use super::{Agent, AgentError, Agents, Plan, Snapshot, check_folder, text_digest};
use crate::adapters::files::same_folder;
use crate::providers::{Past, Row, Search};

/// How many conversations to look at for a search.
const SEARCHED: usize = 500;

/// Conversations that can be imported.
#[derive(Default)]
pub struct Found {
    /// Each with its provider, the last changed first.
    pub sessions: Vec<(String, Earlier)>,
    /// How many were left out because an agent has them.
    pub imported: usize,
    /// Providers that could not say, and why.
    pub errors: Vec<(String, String)>,
}

fn saved_options(metadata: &Map<String, Value>) -> Option<Map<String, Value>> {
    metadata.get("providerOptions")?.as_object().cloned()
}

/// A conversation that is about to become an agent. Nobody else can import one until this is
/// used or dropped.
pub struct Import<'a> {
    provider: String,
    session: String,
    past: Past,
    pub title: Option<String>,
    /// The archived agent that has the conversation.
    archived: Option<String>,
    _importing: MutexGuard<'a, ()>,
}

/// A conversation that a client got from an agent, to go on with it in a new one.
pub struct Resumption {
    pub provider: String,
    pub session: Session,
    /// What the client wants to be different now.
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub config: Config,
}

impl Agents {
    /// Makes an agent that goes on with a conversation, also if another agent has it. That one
    /// comes back if it is archived. Returns the new one with the number of its rows.
    pub async fn resume(&self, asked: Resumption) -> Result<(Agent, usize), AgentError> {
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        let mut owner: Option<(Arc<Live>, Snapshot)> = None;
        for live in live {
            let agent = live.state.lock().await.agent.clone();
            let handle = agent.session.native_handle.as_ref().and_then(Value::as_str);
            let same = [Some(&*agent.session.id), handle].contains(&Some(&*asked.session.id));
            let newer = |(_, other): &(_, Snapshot)| agent.updated_at > other.updated_at;
            if same && agent.provider == asked.provider && owner.as_ref().is_none_or(newer) {
                owner = Some((live, agent));
            }
        }
        if let Some((live, _)) = &owner {
            live.unarchive().await?;
        }
        let made = self.take_over(asked, owner.as_ref().map(|(_, agent)| &**agent));
        let made = made.await;
        if made.is_err()
            && let Some((live, agent)) = &owner
            && let Some(since) = &agent.archived_at
        {
            live.archive(since, None, Away::WithOther).await;
        }
        made
    }

    async fn take_over(
        &self,
        asked: Resumption,
        owner: Option<&Agent>,
    ) -> Result<(Agent, usize), AgentError> {
        let saved = |name: &str| asked.session.metadata.get(name).and_then(Value::as_str);
        let saved = |name: &str| saved(name).map(str::to_owned);
        let before = owner.map(|agent| agent.config.clone()).unwrap_or_default();
        let mode = owner.and_then(|agent| agent.session.mode.clone());
        let options = saved_options(&asked.session.metadata);
        let metadata = |name: &str| asked.session.metadata.get(name).cloned();
        let servers =
            metadata("mcpServers").and_then(|servers| serde_json::from_value(servers).ok());
        let policy = metadata("toolPolicy").and_then(|policy| serde_json::from_value(policy).ok());
        let instructions =
            (asked.config.instructions.or(before.instructions)).or_else(|| saved("systemPrompt"));
        let config = Config {
            model: asked
                .config
                .model
                .or(before.model)
                .or_else(|| saved("model")),
            mode: (asked.config.mode.or(mode).or(before.mode)).or_else(|| saved("modeId")),
            thinking: (asked.config.thinking.or(before.thinking))
                .or_else(|| saved("thinkingOptionId")),
            provider_options: (asked.config.provider_options.or(before.provider_options))
                .or(options),
            instructions: instructions.filter(|text| !text.is_empty()),
            tool_servers: (asked.config.tool_servers.or(before.tool_servers)).or(servers),
            tool_policy: (asked.config.tool_policy.or(before.tool_policy)).or(policy),
        };
        let cwd = asked.cwd.or_else(|| owner.map(|agent| agent.cwd.clone()));
        let cwd = cwd.or_else(|| saved("cwd")).filter(|cwd| !cwd.is_empty());
        if let Some(cwd) = &cwd {
            check_folder(cwd).await?;
        }
        self.provider(&asked.provider)
            .map_err(|error| match error {
                AgentError::NoProvider(id) => AgentError::NoClient(id),
                error => error,
            })?;
        let cwd = cwd.ok_or(AgentError::NoPlace)?;
        let plan = Plan {
            id: Uuid::new_v4().to_string(),
            provider: asked.provider,
            workspace_id: owner.and_then(|agent| agent.workspace_id.clone()),
            title: asked.title.or_else(|| saved("title")),
            visibility: match owner.map(|agent| agent.visibility) {
                Some(Visibility::Internal) => Visibility::Internal,
                _ => Visibility::Shown,
            },
            cwd,
            config,
            ..Plan::default()
        };
        let live = self.open(plan, Some((asked.session, None))).await?;
        let mut state = live.state.lock().await;
        let rows = state.history()?.len();
        Ok((state.agent.clone().into(), rows))
    }

    /// The conversations of these providers, or of all, that no agent has yet.
    pub async fn earlier(
        &self,
        providers: Option<&[String]>,
        cwd: Option<&str>,
        query: Option<&str>,
        limit: usize,
        fits: impl Fn(&Earlier) -> bool,
    ) -> Found {
        let taken = self.taken().await;
        let limited = limit + taken.len();
        let search = Search {
            cwd: cwd.map(str::to_owned),
            limit: if query.is_some() { SEARCHED } else { limited },
            scan: if query.is_some() {
                SEARCHED
            } else {
                limited * 3
            },
        };
        let mut found = self.search(providers, query, &search).await;
        let sessions = &mut found.sessions;
        sessions.retain(|(_, session)| fits(session));
        let before = sessions.len();
        sessions
            .retain(|(provider, session)| !taken.contains(&(provider.clone(), session.id.clone())));
        found.imported = before - sessions.len();
        sessions.truncate(limit);
        found
    }

    /// The last conversations of these providers, or of all, also those that agents have.
    pub async fn conversations(&self, providers: Option<&[String]>) -> Found {
        let search = Search {
            cwd: None,
            limit: SEARCHED,
            scan: SEARCHED,
        };
        self.search(providers, None, &search).await
    }

    async fn search(
        &self,
        providers: Option<&[String]>,
        query: Option<&str>,
        search: &Search,
    ) -> Found {
        let known = self.providers();
        let asked = known.iter().filter(|(id, provider)| {
            let wanted = providers.is_none_or(|wanted| wanted.contains(id));
            wanted && !provider.about().disabled
        });
        let answers = asked.map(|(id, provider)| {
            let answer = provider.earlier(search.clone());
            async move { (id.clone(), answer.await) }
        });
        let mut found = Found::default();
        for (provider, answer) in join_all(answers).await {
            match answer {
                Ok(sessions) => {
                    let mut sessions = sessions.unwrap_or_default();
                    sessions.retain(|session| query.is_none_or(|text| session.mentions(text)));
                    let sessions = sessions
                        .into_iter()
                        .map(|session| (provider.clone(), session));
                    found.sessions.extend(sessions);
                }
                Err(error) => found.errors.push((provider, error.0)),
            }
        }
        let sessions = &mut found.sessions;
        sessions.sort_by(|(_, a), (_, b)| b.changed_at.cmp(&a.changed_at));
        sessions.truncate(search.limit);
        found
    }

    /// The conversations that agents have, each with its provider.
    async fn taken(&self) -> HashSet<(String, String)> {
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        let mut taken = HashSet::new();
        for live in live {
            let agent = &live.state.lock().await.agent;
            // An archived agent can come back by importing its conversation.
            if !agent.session.id.is_empty()
                && (agent.archived_at.is_none() || agent.visibility != Visibility::Shown)
            {
                taken.insert((agent.provider.clone(), agent.session.id.clone()));
            }
            if agent.archived_at.is_none() || agent.visibility != Visibility::Shown {
                for former in &agent.former {
                    let names = [Some(&*former.saved.id), former.native_name()];
                    let names = names.into_iter().flatten();
                    taken.extend(names.map(|name| (former.provider.clone(), name.to_owned())));
                }
            }
        }
        taken
    }

    /// Reads a conversation, so that [`Agents::import`] can make an agent of it.
    pub async fn read_past(
        &self,
        provider: &str,
        session: &str,
        cwd: &str,
    ) -> Result<Import<'_>, AgentError> {
        let known = self.provider(provider)?;
        check_folder(cwd).await?;
        let importing = self.importing.lock().await;
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        let mut archived = None;
        for live in live {
            let agent = &live.state.lock().await.agent;
            let is_current = agent.provider == provider && agent.session.id == session;
            let mut former = agent.former.iter();
            if !is_current && !former.any(|former| former.has_name(provider, session)) {
                continue;
            }
            if agent.archived_at.is_none() {
                return Err(AgentError::AlreadyImported(session.into()));
            }
            if !is_current {
                // It went on with another provider, so it does not come back for this.
                continue;
            }
            archived = Some(agent.clone());
        }
        if let Some(agent) = archived {
            if !same_folder(&agent.cwd, cwd) {
                return Err(AgentError::OtherFolder(session.into()));
            }
            return Ok(Import {
                provider: provider.into(),
                session: session.into(),
                past: Past::default(),
                title: agent.title.clone(),
                archived: Some(agent.id.clone()),
                _importing: importing,
            });
        }
        let past = known.past(session, cwd).await?;
        let mut past = past.ok_or_else(|| AgentError::NoImport(provider.into()))?;
        past.rows = each_letter(past.rows);
        let first = past.rows.iter().find_map(|row| match &row.item {
            Item::UserMessage { text, .. } if !text.trim().is_empty() => Some(text),
            _ => None,
        });
        let title = first.and_then(|first| past.title.clone().or_else(|| title_from(first)));
        Ok(Import {
            provider: provider.into(),
            session: session.into(),
            past,
            title,
            archived: None,
            _importing: importing,
        })
    }

    /// Makes an agent that goes on with a conversation, or brings back the archived agent that
    /// has it. Returns it with the number of its rows.
    pub async fn import(
        &self,
        import: Import<'_>,
        mut plan: Plan,
    ) -> Result<(Agent, usize), AgentError> {
        if let Some(id) = &import.archived {
            let live = self.find(id).await?;
            let adapt = |agent: &mut Agent| agent.move_to(plan.workspace_id, plan.labels);
            return live.bring_back_open(adapt).await;
        }
        plan.title = import.title;
        plan.provider.clone_from(&import.provider);
        let mut past = import.past;
        let mut metadata = std::mem::take(&mut past.metadata);
        if let Some(title) = past.title.take() {
            metadata.insert("title".into(), title.into());
        }
        let config = &mut plan.config;
        config.model = config.model.take().or(past.model.take());
        config.mode = config.mode.take().or(past.mode.take());
        config.thinking = config.thinking.take().or(past.thinking.take());
        if !past.options.is_empty() {
            let options = config.provider_options.get_or_insert_default();
            options.append(&mut past.options);
        }
        let session = Session {
            native_handle: Some(import.session.as_str().into()),
            id: import.session,
            metadata,
            ..Default::default()
        };
        // As in Paseo, these get the name of the provider that a user's own one is made from.
        let provider = session.metadata.get("provider").and_then(Value::as_str);
        let provider = provider.unwrap_or(&import.provider).to_owned();
        let helpers = std::mem::take(&mut past.subagents);
        let live = self.open(plan, Some((session, Some(past)))).await?;
        let mut state = live.state.lock().await;
        for (id, news) in keep_subagents(&self.storage, &state.agent, &provider, helpers)? {
            state.publish_subagent(id, news);
        }
        let rows = state.history()?.len();
        Ok((state.agent.clone().into(), rows))
    }
}

/// The rows of an earlier conversation, with one for each message in a marked text.
pub fn each_letter(rows: Vec<Row>) -> Vec<Row> {
    let rows = rows.into_iter().flat_map(|Row { item, at }| {
        let rows = shown(item, text_digest).into_iter();
        rows.map(move |item| Row {
            item,
            at: at.clone(),
        })
    });
    rows.collect()
}
