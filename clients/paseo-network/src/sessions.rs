//! Sessions of the providers, and importing one.

use paseo_client::Failure;
use paseo_client::sessions::{Import, Wanted, imported};
use paseo_protocol::{AgentSnapshotPayload, FetchRecentProviderSessionsResponseMessagePayload};

use crate::client::Client;

impl Client {
    /// Lists sessions that are not agents yet. A provider that fails says so in the answer.
    pub async fn recent_sessions(
        &self,
        wanted: &Wanted,
    ) -> Result<FetchRecentProviderSessionsResponseMessagePayload, Failure> {
        let answer = self.ask(wanted.question()).await?;
        Ok(answer.payload.clone())
    }

    /// Makes an agent of a session, and shows it. The daemon has no name for the request, so it must
    /// not get it again after a lost connection.
    pub async fn import_session(&self, import: &Import) -> Result<AgentSnapshotPayload, Failure> {
        let agent = imported(&*self.ask(import.question()).await?)?;
        self.accept_agent(agent.clone());
        self.settled().await?;
        Ok(agent)
    }
}
