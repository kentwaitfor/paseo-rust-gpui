//! What agents may do to others and to themselves with the daemon's tools.

use std::collections::HashMap;

use paseo_core::agents::caller::{self, InMode, OwnChange, Refusal, with_facts};
use paseo_core::agents::{Agent, Mode, Status, is_full_id, patch};
use serde_json::{Map, Value};

use super::{AgentError, Agents};
use crate::catalogs::Offered;

/// How many agents an error names when the start of an id fits several.
const NAMED: usize = 5;

impl Agents {
    /// The id of the agent that an agent means by an id or by the start of one. An id that nobody
    /// has stays as it is.
    pub async fn meant(&self, text: &str) -> Result<String, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Agent ID cannot be empty".into());
        }
        let mut agents = self.all(true).await;
        agents.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
        meant(text, agents.into_iter().map(|agent| agent.id.clone()))
    }

    async fn labels(&self) -> HashMap<String, Map<String, Value>> {
        let agents = self.also_internal().await.into_iter();
        agents
            .map(|agent| (agent.id.clone(), agent.labels.clone()))
            .collect()
    }

    /// Whether the agent is in the middle of something, or messages go to it soon.
    pub async fn has_work(&self, id: &str) -> Result<bool, AgentError> {
        let live = self.find(id).await?;
        let state = live.state.lock().await;
        let begins = matches!(state.agent.status(), Status::Running | Status::Initializing);
        Ok(begins || state.goes_on())
    }

    /// Whether a message can join the agent's turn. A closed conversation takes none.
    pub async fn can_steer(&self, id: &str) -> bool {
        let live = self.find(id).await;
        live.is_ok_and(|live| live.can_steer())
    }

    /// Only an agent that works for the caller, also through others, passes.
    pub async fn check_below(
        &self,
        caller: &str,
        target: &str,
        action: &str,
    ) -> Result<(), Refusal> {
        let labels = self.labels().await;
        caller::check_below(caller, target, action, |id| labels.get(id).cloned())
    }

    /// Those that work for the caller, also through others.
    pub async fn below(&self, caller: &str) -> Vec<String> {
        let labels = self.labels().await;
        let below = |id: &&String| caller::is_below(caller, id, |id| labels.get(id).cloned());
        labels.keys().filter(below).cloned().collect()
    }

    /// The modes that the agent can be in, with all that is known about them.
    pub async fn modes_of(&self, agent: &Agent) -> Vec<Mode> {
        let own = &agent.session.modes;
        let folder = Some(agent.cwd.clone());
        let entry = self.catalogs.one(&folder, &agent.provider).await;
        match entry.map(|entry| entry.offered) {
            Some(Offered::Ready { catalog, .. }) => with_facts(own, &catalog.modes),
            _ => own.clone(),
        }
    }

    /// An agent cannot allow itself more than it may do now. An option that is `null` goes.
    pub async fn check_own_change(
        &self,
        id: &str,
        mode: Option<&str>,
        options: Option<&Map<String, Value>>,
    ) -> Result<(), String> {
        if mode.is_none() && options.is_none() {
            return Ok(());
        }
        let agent = self.get(id).await;
        let agent = agent.map_err(|_| format!("Agent {id} not found"))?;
        let provider = self.catalogs.provider(&agent.provider);
        let asks_nobody = |options| {
            let provider = provider.as_ref();
            provider.is_some_and(|provider| provider.asks_nobody(options))
        };
        let mut next = agent.options.clone();
        if let (Some(options), Some(provider)) = (options, &provider) {
            let mut set = Map::new();
            patch(&mut set, options);
            let full = provider.options(set);
            let changed = options.keys().map(|name| {
                let value = full.get(name).cloned();
                (name.clone(), value.unwrap_or_default())
            });
            patch(&mut next, &changed.collect());
        }
        let chosen = agent.session.mode.as_deref();
        let modes = self.modes_of(&agent).await;
        let now = InMode {
            provider: &agent.provider,
            mode: chosen.or(agent.config.mode.as_deref()),
            modes: &modes,
            asks_nobody: asks_nobody(&agent.options),
        };
        let change = OwnChange {
            mode,
            asks_nobody: asks_nobody(&next),
        };
        let usual = provider.as_ref().and_then(|it| it.about().default_mode);
        caller::check_own_change(now, change, usual.as_deref()).map_err(|error| error.to_string())
    }

    /// Ends the agent's conversation with its provider. The next message opens it again. An agent
    /// that is not there is no error.
    pub async fn put_down(&self, id: &str) {
        let live = self.live.read().await.get(id).cloned();
        if let Some(live) = live {
            live.put_down().await;
        }
    }

    /// Stops the running turn. `false` if there is none, or if it did not stop.
    pub async fn stop(&self, id: &str) -> Result<bool, AgentError> {
        if self.get(id).await?.turn().is_none() {
            return Ok(false);
        }
        match self.cancel(id).await {
            Ok(()) => Ok(true),
            Err(AgentError::StillRunning { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }
}

/// `ids` are all that there are.
fn meant(text: &str, ids: impl Iterator<Item = String>) -> Result<String, String> {
    let lower = text.to_lowercase();
    let mut found: Vec<_> = ids
        .filter(|id| id.to_lowercase().starts_with(&lower))
        .collect();
    if is_full_id(text) || found.iter().any(|id| id == text) {
        // Without the exact one, an id in other letters counts.
        let exact = found.iter().find(|id| *id == text).or(found.first());
        return Ok(exact.map_or(text, |id| id).into());
    }
    match &*found {
        [] => Ok(text.into()),
        [_] => Ok(found.remove(0)),
        _ => Err(ambiguous(text, &found)),
    }
}

/// What an agent reads when the start of an id fits several others.
pub fn ambiguous(text: &str, found: &[String]) -> String {
    let more = if found.len() > NAMED { ", …" } else { "" };
    let named = found[..found.len().min(NAMED)].join(", ");
    format!(
        "Agent ID prefix \"{text}\" is ambiguous ({named}{more}). Pass a longer prefix or the full \
         agent UUID."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaa-0000-4000-8000-000000000001";
    const B: &str = "aaaaaaab-0000-4000-8000-000000000002";

    #[test]
    fn an_agent_is_found_by_the_start_of_its_id() {
        let find = |text: &str| meant(text, [A, B].map(str::to_owned).into_iter());
        assert_eq!(find(A).unwrap(), A);
        assert_eq!(find(&A.to_uppercase()).unwrap(), A);
        assert_eq!(find("AAAAAAAB").unwrap(), B);
        assert_eq!(find("c").unwrap(), "c");
        let other = "cccccccc-0000-4000-8000-000000000003";
        assert_eq!(find(other).unwrap(), other);
        assert_eq!(
            find("aaa").unwrap_err(),
            format!(
                "Agent ID prefix \"aaa\" is ambiguous ({A}, {B}). Pass a longer prefix or the full \
                 agent UUID."
            )
        );
        let many: Vec<_> = (0..6).map(|n| format!("a{n}")).collect();
        let error = meant("a", many.into_iter()).unwrap_err();
        assert!(error.contains("(a0, a1, a2, a3, a4, …)"), "{error}");
    }
}
