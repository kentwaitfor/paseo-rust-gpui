//! The subagents of an agent: those that its provider started, and those that Paseo runs.

use paseo_client::Failure;
use paseo_client::subagents::{Shown, SubagentKey};
use paseo_protocol::{
    AgentDetachRequestMessage, ProviderSubagentsArchiveRequestMessage, UpdateAgentRequestMessage,
};
use tokio::sync::watch;

use crate::client::Client;
use crate::prompts::refused;

/// The daemon can archive subagents of providers.
const ARCHIVES: &str = "providerSubagentArchive";

impl Client {
    /// The subagents that providers started, of each agent that is followed.
    pub fn subagents(&self) -> FollowedSubagents {
        FollowedSubagents {
            shown: self.subagents.clone(),
        }
    }

    /// Asks for what the provider started for an agent, and keeps it up to date from now on, over
    /// all connections to come. An old daemon has none.
    pub fn follow_subagents(&self, agent: &str) {
        let agent = agent.to_owned();
        self.with_subagents(move |subagents, connection, now| {
            subagents.follow(now, connection, &agent);
        });
    }

    /// Loads what a subagent of a provider said and did, and asks for whatever is missing until it
    /// is closed.
    pub fn open_subagent(&self, key: SubagentKey) {
        self.with_subagents(move |subagents, connection, now| {
            subagents.open(now, connection, &key);
        });
    }

    /// Nobody looks at the subagent any more. What is there stays.
    pub fn close_subagent(&self, key: SubagentKey) {
        self.with_subagents(move |subagents, _, _| subagents.close(&key));
    }

    /// Asks for older rows of a subagent, unless there are none or that runs already.
    pub fn load_older_of_subagent(&self, key: SubagentKey) {
        self.with_subagents(move |subagents, connection, now| {
            subagents.load_older(now, connection, &key);
        });
    }

    /// Archives subagents of a provider, except those that work. They are gone at once, and come
    /// back if the daemon does not archive them. An older daemon can't, so they are only hidden.
    ///
    /// `starter` is the subagent whose list they are in, if they are not in that of the agent. Let
    /// this run to its end.
    pub async fn archive_subagents(
        &self,
        agent: &str,
        ids: Vec<String>,
        starter: Option<&str>,
    ) -> Result<(), Failure> {
        if ids.is_empty() {
            return Ok(());
        }
        let parent = agent.to_owned();
        let server = self.status().server;
        if !server.is_some_and(|server| server.can(ARCHIVES)) {
            self.with_subagents(move |subagents, _, _| subagents.hide(&parent, &ids));
            return Ok(());
        }
        let (family, all) = (parent.clone(), ids.clone());
        self.with_subagents(move |subagents, _, _| subagents.archive(&family, &all));
        let asked = ProviderSubagentsArchiveRequestMessage {
            r#type: Default::default(),
            request_id: String::new(),
            parent_agent_id: agent.into(),
            subagent_ids: Some(ids.clone()),
            parent_subagent_id: starter.map(|starter| Some(starter.into())),
        };
        let result = self.ask(asked).await.and_then(|answer| {
            let error = answer.payload.error.clone();
            match error.filter(|error| !error.is_empty()) {
                Some(error) => Err(refused::<ProviderSubagentsArchiveRequestMessage>(error)),
                None => Ok(answer.payload.archived.clone()),
            }
        });
        let (told, result) = match result {
            Ok(archived) => (Some(archived), Ok(())),
            Err(failure) => (None, Err(failure)),
        };
        self.with_subagents(move |subagents, _, _| match told {
            Some(archived) => subagents.archived(&parent, &ids, &archived),
            None => subagents.not_archived(&parent, &ids),
        });
        result
    }

    /// Makes an agent that another one started stand for itself.
    pub async fn detach_agent(&self, agent: &str) -> Result<(), Failure> {
        let asked = AgentDetachRequestMessage {
            r#type: Default::default(),
            agent_id: agent.into(),
            request_id: String::new(),
        };
        let answer = self.ask(asked).await?;
        if answer.payload.accepted {
            return Ok(());
        }
        let error = answer.payload.error.clone();
        let error = error.unwrap_or_else(|| "detachAgent rejected".into());
        Err(refused::<AgentDetachRequestMessage>(error))
    }

    pub async fn rename_agent(&self, agent: &str, name: &str) -> Result<(), Failure> {
        let asked = UpdateAgentRequestMessage {
            r#type: Default::default(),
            agent_id: agent.into(),
            name: Some(name.into()),
            labels: None,
            request_id: String::new(),
        };
        let answer = self.ask(asked).await?;
        if answer.payload.accepted {
            return Ok(());
        }
        let error = answer.payload.error.clone();
        let error = error.unwrap_or_else(|| "updateAgent rejected".into());
        Err(refused::<UpdateAgentRequestMessage>(error))
    }
}

/// The subagents that providers started.
pub struct FollowedSubagents {
    shown: watch::Receiver<Shown>,
}

impl FollowedSubagents {
    pub fn shown(&self) -> Shown {
        self.shown.borrow().clone()
    }

    /// Waits until there is something else to see. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<Shown> {
        self.shown.changed().await.ok()?;
        Some(self.shown.borrow_and_update().clone())
    }
}
