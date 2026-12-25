//! The providers of a daemon, and what the user chooses for an agent.

use std::sync::{Mutex, PoisonError};

use paseo_client::Failure;
use paseo_client::directory::{Choice, Notice};
use paseo_client::providers::{Catalog, Catalogs, Told};
use paseo_protocol::{
    ListProviderFeaturesRequestMessageDraftConfig, ProviderControlsListRequestMessage,
    ProviderControlsListResponseMessagePayload, RefreshProvidersSnapshotRequestMessage,
    SessionEventSubscription, SessionEventsSetSubscriptionRequest, SessionOutboundMessage,
};
use tokio::sync::oneshot;

use crate::client::{Client, Event, Subscription};
use crate::prompts::refused;

/// The catalogs that came so far, for all who follow providers over one client.
#[derive(Default)]
pub(crate) struct Held(Mutex<Catalogs>);

impl Held {
    fn with<T>(&self, act: impl FnOnce(&mut Catalogs) -> T) -> T {
        // Each act leaves it whole, so one that panicked broke nothing.
        act(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The providers for agents in one folder, for as long as somebody has this.
pub struct Providers {
    client: Client,
    folder: Option<String>,
    events: Subscription<SessionEventsSetSubscriptionRequest>,
}

/// Slashes at the end do not make it another folder.
fn plain(folder: Option<&str>) -> Option<&str> {
    let folder = folder.filter(|folder| !folder.trim().is_empty())?;
    let plain = folder.trim_end_matches('/');
    Some(if plain.is_empty() { "/" } else { plain })
}

impl Providers {
    /// Waits for what comes next, first of all for what there is now. After a lost connection it
    /// comes again. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<Result<Catalog, Failure>> {
        loop {
            match self.events.next().await? {
                Ok(Event::Snapshot(_)) => {
                    let can = |feature| {
                        let server = self.client.status().server;
                        server.is_some_and(|server| server.can(feature))
                    };
                    if can("providersSnapshot") {
                        return Some(self.ask().await);
                    }
                }
                Ok(Event::Update(message)) => {
                    let SessionOutboundMessage::ProvidersSnapshotUpdate(update) = &*message else {
                        continue;
                    };
                    let said = &update.payload;
                    if plain(said.cwd.as_deref()) != self.folder.as_deref() {
                        continue;
                    }
                    let told = Told::from(said.clone());
                    let taken = self.client.held.with(|held| held.take(told));
                    return Some(match taken {
                        Ok(Some(catalog)) => Ok(catalog),
                        Ok(None) => self.ask().await,
                        Err(failure) => Err(failure),
                    });
                }
                // Only terminals send these.
                Ok(Event::Bytes(_)) => {}
                Err(failure) => return Some(Err(failure)),
            }
        }
    }

    async fn ask(&self) -> Result<Catalog, Failure> {
        let held = &self.client.held;
        // Another folder can push out a catalog just when the daemon names it.
        for _ in 0..2 {
            let question = held.with(|held| held.question(self.folder.as_deref()));
            let answer = self.client.ask(question).await?;
            let told = Told::from(answer.payload.clone());
            if let Some(catalog) = held.with(|held| held.take(told))? {
                return Ok(catalog);
            }
        }
        Err(Failure::Broken("get_providers_snapshot_response".into()))
    }
}

impl Client {
    /// The providers for agents in a folder, over all connections to come.
    pub fn providers(&self, folder: Option<&str>) -> Providers {
        let events = self.subscribe(SessionEventsSetSubscriptionRequest {
            r#type: Default::default(),
            request_id: String::new(),
            events: vec![SessionEventSubscription::ProvidersSnapshotUpdate],
            notifications: None,
        });
        Providers {
            client: self.clone(),
            folder: plain(folder).map(Into::into),
            events,
        }
    }

    /// Lets the daemon look again whether a provider works. What it finds comes with
    /// [`Self::providers`].
    pub async fn retry_provider(&self, folder: &str, provider: String) -> Result<(), Failure> {
        let question = RefreshProvidersSnapshotRequestMessage {
            r#type: Default::default(),
            cwd: plain(Some(folder)).map(Into::into),
            providers: Some(vec![provider]),
            request_id: String::new(),
        };
        self.ask(question).await.map(drop)
    }

    /// The options that an agent would have, and what is chosen.
    pub async fn provider_controls(
        &self,
        draft_config: ListProviderFeaturesRequestMessageDraftConfig,
    ) -> Result<ProviderControlsListResponseMessagePayload, Failure> {
        type Asked = ProviderControlsListRequestMessage;
        let question = Asked {
            r#type: Default::default(),
            draft_config,
            request_id: String::new(),
        };
        let answer = self.ask(question).await?;
        let said = answer.payload.clone();
        let error = said.error.clone().flatten();
        match error.filter(|error| !error.is_empty()) {
            Some(error) => Err(refused::<Asked>(error)),
            None => Ok(said),
        }
    }

    /// Chooses something for an agent, which shows before the daemon agrees. Let this run to its
    /// end. The provider can have something to say about it.
    pub async fn choose(&self, agent: &str, choice: Choice) -> Result<Option<Notice>, Failure> {
        let (sender, answer) = oneshot::channel();
        let done = Box::new(move |result| {
            // Nobody may wait for it any more.
            let _ = sender.send(result);
        });
        let agent = agent.to_owned();
        self.with_directory_connected(move |directory, connection, now| {
            directory.choose(now, connection, &agent, choice, done);
        });
        answer.await.unwrap_or(Err(Failure::Closed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_the_same_with_a_slash() {
        assert_eq!(plain(Some("/a/b/")), Some("/a/b"));
        assert_eq!(plain(Some("/")), Some("/"));
        assert_eq!(plain(Some(" ")), None);
        assert_eq!(plain(None), None);
    }
}
