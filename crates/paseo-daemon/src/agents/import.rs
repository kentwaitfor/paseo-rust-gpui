//! Goes on with conversations that a provider has from before.

use std::collections::HashSet;

use futures_util::future::join_all;
use paseo_core::agents::{Earlier, Visibility, title_from};
use paseo_core::timeline::Item;
use tokio::sync::MutexGuard;

use super::{Agent, AgentError, Agents, Plan, check_folder, now};
use crate::adapters::files::same_folder;
use crate::providers::{Past, Search};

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

impl Agents {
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
        let asked = self.providers.iter().filter(|(id, provider)| {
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
        sessions.retain(|(_, session)| fits(session));
        let before = sessions.len();
        sessions
            .retain(|(provider, session)| !taken.contains(&(provider.clone(), session.id.clone())));
        found.imported = before - sessions.len();
        sessions.truncate(limit);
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
            if agent.provider != provider || agent.session.id != session {
                continue;
            }
            if agent.archived_at.is_none() {
                return Err(AgentError::AlreadyImported(session.into()));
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
                title: agent.title,
                archived: Some(agent.id),
                _importing: importing,
            });
        }
        let past = known.past(session, cwd).await?;
        let past = past.ok_or_else(|| AgentError::NoImport(provider.into()))?;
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
        let now = now();
        plan.title = import.title;
        plan.provider.clone_from(&import.provider);
        let mut metadata = import.past.metadata;
        if let Some(title) = import.past.title {
            metadata.insert("title".into(), title.into());
        }
        let session = paseo_core::agents::Session {
            native_handle: Some(import.session.as_str().into()),
            id: import.session,
            metadata,
            ..Default::default()
        };
        let rows = import.past.rows.into_iter();
        let rows = rows.map(|row| (row.item, row.at.unwrap_or_else(|| now.clone())));
        let live = self.open(plan, Some((session, rows.collect()))).await?;
        let mut state = live.state.lock().await;
        let rows = state.history()?.entries().len();
        Ok((state.agent.clone(), rows))
    }
}
