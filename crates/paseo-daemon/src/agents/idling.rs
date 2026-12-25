//! Stops the programs of agents that did nothing for an hour.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use paseo_core::agents::idling::{Clocks, Open, family};

use super::Agents;
use super::live::Live;
use crate::providers::ProviderError;

/// How often the agents are looked at.
const AGAIN: Duration = Duration::from_mins(1);
/// How long a provider may take to say whether its program can stop.
const ANSWER_LIMIT: Duration = Duration::from_secs(10);

/// Why a program goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Need {
    /// The provider has a use for it.
    Used,
    /// The provider could not say.
    Unknown(ProviderError),
}

/// Looks at the agents until the daemon ends, while the user `wants` that.
pub async fn stop_idle(agents: Arc<Agents>, wants: impl Fn() -> bool) {
    let mut clocks = Clocks::default();
    loop {
        tokio::time::sleep(AGAIN).await;
        sweep(&agents, &mut clocks, now(), &wants).await;
    }
}

fn now() -> Duration {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.unwrap_or_default()
}

/// Stops what is due, and returns the ids of the agents.
async fn sweep(
    agents: &Agents,
    clocks: &mut Clocks,
    now: Duration,
    wants: &impl Fn() -> bool,
) -> Vec<String> {
    let mut stopped = vec![];
    if !wants() {
        return stopped;
    }
    let all = open(agents, None).await;
    clocks.follow(&all, now);
    let mut needs = HashMap::new();
    for root in all.iter().filter(|open| open.can_return) {
        let family = family(root, &all);
        let need = match family.iter().all(|open| open.is_free) {
            true => need(agents, &family, &mut needs).await,
            false => Some(Need::Used),
        };
        if !wants() {
            break;
        }
        match need {
            Some(Need::Used) => clocks.hold(root, now),
            Some(Need::Unknown(error)) => {
                tracing::warn!(agent = root.agent, %error, "an idle agent goes on");
            }
            None if !clocks.is_due(root, now) => {}
            None => {
                let Ok(live) = agents.find(&root.agent).await else {
                    continue;
                };
                // A message that comes now waits until this is decided.
                let alone = live.alone().await;
                let all = open(agents, Some(&root.agent)).await;
                let own = all.iter().find(|open| open.agent == root.agent);
                let is_as_before =
                    own.is_some_and(|own| is_same(&self::family(own, &all), &family));
                if !wants() {
                    break;
                }
                if is_as_before {
                    live.rest().await;
                    tracing::info!(agent = root.agent, "stopped the program of an idle agent");
                    stopped.push(root.agent.clone());
                } else {
                    clocks.hold(root, now);
                }
                drop(alone);
            }
        }
    }
    stopped
}

/// The open conversations, the first opened first. The caller holds the locks of the agent `held`.
async fn open(agents: &Agents, held: Option<&str>) -> Vec<Open> {
    let live: Vec<_> = agents.live.read().await.values().cloned().collect();
    let mut all = vec![];
    for live in live {
        all.extend(live.as_open(held).await);
    }
    all.sort_by_key(|open| open.conversation);
    all
}

/// Whether these are the same conversations, and nothing happened in them.
fn is_same(family: &[&Open], before: &[&Open]) -> bool {
    let is_free = family.iter().all(|open| open.is_free);
    is_free && family.len() == before.len() && family.iter().all(|open| before.contains(open))
}

/// Asks the providers of a family. `needs` has what they said against it before. As in Paseo, a
/// clear answer counts more than none, whoever gives it.
async fn need(agents: &Agents, family: &[&Open], needs: &mut HashMap<u64, Need>) -> Option<Need> {
    let mut unknown = None;
    for open in family {
        let need = match needs.get(&open.conversation) {
            Some(need) => Some(need.clone()),
            None => match agents.find(&open.agent).await {
                Ok(live) => ask(&live).await,
                Err(_) => None,
            },
        };
        let Some(need) = need else {
            continue;
        };
        needs.insert(open.conversation, need.clone());
        match need {
            Need::Used => return Some(need),
            Need::Unknown(_) => unknown = unknown.or(Some(need)),
        }
    }
    unknown
}

async fn ask(live: &Live) -> Option<Need> {
    match tokio::time::timeout(ANSWER_LIMIT, live.can_stop()).await {
        Ok(Ok(true)) => None,
        Ok(Ok(false)) => Some(Need::Used),
        Ok(Err(error)) => Some(Need::Unknown(error)),
        Err(_) => Some(Need::Unknown(ProviderError(
            "the provider did not say in time whether its program can stop".into(),
        ))),
    }
}

#[cfg(test)]
mod tests;
