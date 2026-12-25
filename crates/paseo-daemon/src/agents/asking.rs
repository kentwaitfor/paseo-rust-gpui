//! Asks a model something for the daemon itself. No client sees the conversation, and nobody goes
//! back to it.

use std::time::Duration;

use paseo_core::agents::{Config, Helper, Offer, Outcome};
use paseo_core::timeline::History;

use super::{Agents, now};
use crate::catalogs::Offered;
use crate::providers::{Event, Handle, Opened, Opening, ProviderError, What};
use tokio::sync::mpsc;
use uuid::Uuid;

/// For all helpers together, so that one that hangs does not hang forever.
const LIMIT: Duration = Duration::from_secs(300);
/// How often a helper can answer in another way than asked.
const TRIES: usize = 3;

/// What a helper is asked.
pub struct Question<'a, T> {
    /// The name of the conversation, for providers that keep one.
    pub title: &'static str,
    pub text: String,
    /// Takes an answer, or says what is wrong with it.
    pub read: &'a (dyn Fn(&str) -> Result<T, Vec<String>> + Sync),
    /// The words for the next try.
    pub again: &'a (dyn Fn(&str, &[String]) -> String + Sync),
}

impl Agents {
    /// The providers that are switched on, with their models.
    pub async fn offers(&self, cwd: &str) -> Vec<Offer> {
        let entries = self.catalogs.all(&Some(cwd.to_owned())).await;
        let on = entries.into_iter().filter(|entry| !entry.about.disabled);
        let offers = on.map(|entry| Offer {
            provider: entry.provider,
            models: match entry.offered {
                Offered::Ready { catalog, .. } => catalog.models.clone(),
                _ => vec![],
            },
        });
        offers.collect()
    }

    /// Asks one helper after another until one gives an answer that can be read. `None` if none
    /// does.
    pub async fn ask<T>(
        &self,
        helpers: &[Helper],
        cwd: &str,
        question: Question<'_, T>,
    ) -> Option<T> {
        let asking = async {
            for helper in helpers {
                match self.ask_one(helper, cwd, &question).await {
                    Ok(answer) => return Some(answer),
                    Err(error) => {
                        let Helper {
                            provider, model, ..
                        } = helper;
                        tracing::warn!(%error, provider, model, "a helper gave no answer");
                    }
                }
            }
            None
        };
        // Whoever still works on it is stopped, because nothing holds their conversation then.
        let asked = tokio::time::timeout(LIMIT, asking).await;
        asked.unwrap_or_else(|_| {
            tracing::warn!("the helpers took too long");
            None
        })
    }

    async fn ask_one<T>(
        &self,
        helper: &Helper,
        cwd: &str,
        question: &Question<'_, T>,
    ) -> Result<T, ProviderError> {
        let provider = self.provider(&helper.provider);
        let provider = provider.map_err(|error| ProviderError(error.to_string()))?;
        let opening = Opening {
            agent: Uuid::new_v4().to_string(),
            title: Some(question.title.into()),
            cwd: cwd.into(),
            config: Config {
                model: helper.model.clone(),
                thinking: helper.thinking.clone(),
                ..Config::default()
            },
            passing: true,
            ..Opening::default()
        };
        let Opened {
            mut events, handle, ..
        } = provider.open(opening).await?;
        let mut text = question.text.clone();
        let mut last = Err(ProviderError(String::new()));
        for _ in 0..TRIES {
            let answer = match answer(&*handle, &mut events, &text).await {
                Ok(answer) => answer,
                Err(error) => {
                    last = Err(error);
                    break;
                }
            };
            match (question.read)(&answer) {
                Ok(answer) => {
                    last = Ok(answer);
                    break;
                }
                Err(issues) => {
                    text = (question.again)(&question.text, &issues);
                    let issues = issues.join("; ");
                    last = Err(ProviderError(format!(
                        "the answer has another form: {issues}"
                    )));
                }
            }
        }
        handle.close().await;
        last
    }
}

/// The last thing that the provider says in answer to a message.
async fn answer(
    handle: &dyn Handle,
    events: &mut mpsc::Receiver<Event>,
    text: &str,
) -> Result<String, ProviderError> {
    let turn = Uuid::new_v4().to_string();
    let mut history = History::new(String::new());
    handle.prompt(&turn, &text.into()).await?;
    while let Some(Event { turn: of, what }) = events.recv().await {
        if of != turn {
            continue;
        }
        match what {
            What::Item(item) => {
                let Ok(_) = history.append("", item, Some(&turn), &now());
            }
            // Nobody is there to answer.
            What::Asked(_) => return Err(ProviderError("it asks the user something".into())),
            What::Ended(Outcome::Completed { .. }) => {
                let Ok(message) = history.last_message();
                return Ok(message.unwrap_or_default());
            }
            What::Ended(Outcome::Failed { error, .. } | Outcome::Canceled { reason: error }) => {
                return Err(ProviderError(error));
            }
            _ => {}
        }
    }
    Err(ProviderError("the conversation closed".into()))
}
