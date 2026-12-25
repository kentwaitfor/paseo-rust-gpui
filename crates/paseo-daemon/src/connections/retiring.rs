//! Archives agents that should be gone after their first turn, and what was made for an agent.

use std::sync::Arc;

use tokio::sync::mpsc;

use super::Daemon;
use super::lanes::Ended;
use super::outbox::Outbox;
use super::sessions::Session;
use super::workspace_requests::{Put, Warn, put_away, summary};
use crate::updates::{News, Update, Updates};

/// How a new agent ends.
pub struct Retiring {
    daemon: Arc<Daemon>,
    /// Who asked for the agent.
    by: Arc<Session>,
    after_turn: bool,
}

/// Says when an agent's next turn is over. Ends if the agent is deleted before that.
struct Turn(mpsc::UnboundedReceiver<()>);

impl Turn {
    fn next_of(agent: &str, updates: &Updates) -> Self {
        let (tell, heard) = mpsc::unbounded_channel();
        let id = agent.to_owned();
        updates.listen(move |update| match &**update {
            Update::Stream(stream) if stream.agent == id => {
                let is_over = matches!(stream.news, News::Ended { .. });
                // Nobody may be there to hear it.
                !is_over || tell.send(()).is_err()
            }
            Update::Removed { agent, .. } => *agent != id,
            _ => true,
        });
        Self(heard)
    }

    async fn over(mut self) -> bool {
        self.0.recv().await.is_some()
    }
}

/// An agent that is archived when its turn is over.
pub struct Leaver<'a> {
    retiring: &'a Retiring,
    agent: &'a str,
    turn: Turn,
}

impl Retiring {
    pub fn new(daemon: &Arc<Daemon>, outbox: &Outbox, after_turn: bool) -> Self {
        Self {
            daemon: Arc::clone(daemon),
            by: Arc::clone(&outbox.session),
            after_turn,
        }
    }

    /// Archives the workspace of an agent that was not made after all, and deletes its worktree.
    pub async fn undo(&self, workspace: &str) {
        put_unwanted_away(&self.daemon, workspace, None, &self.by).await;
    }

    /// Has to be there before the agent begins, because its first turn can be short. `None` for an agent that stays.
    pub fn leaver<'a>(&'a self, agent: &'a str) -> Option<Leaver<'a>> {
        let turn = || Turn::next_of(agent, &self.daemon.updates);
        self.after_turn.then(|| Leaver {
            retiring: self,
            agent,
            turn: turn(),
        })
    }
}

impl Leaver<'_> {
    /// Archives the agent after its turn, with the `workspace` that was made for it. If the turn did not begin, the
    /// next one counts.
    pub fn leave(self, has_begun: bool, workspace: Option<String>) {
        let Self {
            retiring,
            agent,
            turn,
        } = self;
        let daemon = Arc::clone(&retiring.daemon);
        let turn = match has_begun {
            true => turn,
            false => Turn::next_of(agent, &daemon.updates),
        };
        let (agent, by) = (agent.to_owned(), Arc::clone(&retiring.by));
        tokio::spawn(async move {
            if !turn.over().await {
                return;
            }
            if let Some(workspace) = workspace {
                put_unwanted_away(&daemon, &workspace, Some(agent), &by).await;
            } else if let Err(error) = daemon.agents.archive(&agent).await {
                tracing::warn!(%error, agent, "an agent was not archived after its turn");
            }
        });
    }
}

/// Archives a workspace unless something would be lost with it. The `agent` that ends now does not count.
async fn put_unwanted_away(
    daemon: &Arc<Daemon>,
    workspace: &str,
    agent: Option<String>,
    by: &Arc<Session>,
) {
    let why = match put_away(daemon, workspace, false, Warn::Except(agent), by).await {
        Ended::Away(Put::Away { .. }) => return,
        Ended::Away(Put::Blocked(warnings)) => summary(&warnings).unwrap_or_default(),
        Ended::Canceled(_) => "somebody wants it back".into(),
        Ended::Failed(error) => error,
    };
    tracing::warn!(why, workspace, "a workspace was not archived by itself");
}

#[cfg(test)]
mod tests {
    use paseo_core::agents::Outcome;

    use super::*;
    use crate::updates::Stream;

    fn tell(updates: &Updates, agent: &str, news: News) {
        updates.publish(Update::Stream(Box::new(Stream {
            agent: agent.into(),
            provider: "p".into(),
            turn: None,
            at: String::new(),
            news,
        })));
    }

    fn end() -> News {
        News::Ended {
            outcome: Outcome::Completed {
                usage: None,
                metrics: vec![],
            },
            metrics: vec![],
            next_turn: false,
        }
    }

    #[tokio::test]
    async fn hears_when_the_turn_of_its_agent_is_over() {
        let updates = Updates::default();
        let mut turn = Turn::next_of("a", &updates);
        tell(&updates, "b", end());
        tell(&updates, "a", News::Started);
        assert!(turn.0.try_recv().is_err());
        tell(&updates, "a", end());
        tell(&updates, "a", end());
        assert!(turn.0.try_recv().is_ok());
        assert!(!turn.over().await, "it was told only once");
    }

    #[tokio::test]
    async fn stops_to_listen_for_an_agent_that_is_gone() {
        let updates = Updates::default();
        let turn = Turn::next_of("a", &updates);
        updates.publish(Update::Removed {
            agent: "a".into(),
            workspace: None,
        });
        assert!(!turn.over().await);
    }
}
