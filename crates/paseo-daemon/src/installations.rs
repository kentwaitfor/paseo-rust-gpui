//! Whether the programs of the providers are installed, and what people who look for a fault can
//! read about them. Nothing here goes online or installs anything.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared, join_all};
use tokio::time::Instant;

use crate::catalogs::{Catalogs, LIMIT, Offered};
use crate::providers::{Installation, Pages, Provider};

/// How long a provider may look for its program.
const LOOK_LIMIT: Duration = Duration::from_secs(20);
/// For so long an answer counts, also if it was a failure.
const FRESH: Duration = Duration::from_secs(30);
/// For so long it counts whether a program starts.
const PRESENT_FRESH: Duration = Duration::from_secs(60);
const FAILURE_FRESH: Duration = Duration::from_secs(10);

/// The text says why a provider could not look.
pub type Look = Result<Installation, String>;

type Answer<T> = Shared<BoxFuture<'static, Result<T, String>>>;

struct Known<T> {
    /// Other settings make another provider, which has to look by itself.
    provider: Weak<dyn Provider>,
    look: Answer<T>,
    /// Until then the answer counts. Not known while somebody looks.
    until: Arc<OnceLock<Instant>>,
}

impl<T> Known<T> {
    fn counts(&self, provider: &Arc<dyn Provider>, again: bool) -> bool {
        let is_same = std::ptr::addr_eq(self.provider.as_ptr(), Arc::as_ptr(provider));
        let until = self.until.get();
        is_same && until.is_none_or(|until| !again && Instant::now() < *until)
    }
}

/// The last answer about each provider. Those who ask at the same time get the same one.
struct Looks<T>(Mutex<HashMap<String, Known<T>>>);

impl<T> Default for Looks<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: Clone + Send + Sync + 'static> Looks<T> {
    /// `fresh` is how long an answer counts.
    fn look(
        &self,
        id: &str,
        provider: &Arc<dyn Provider>,
        again: bool,
        look: impl Future<Output = Result<T, String>> + Send + 'static,
        fresh: fn(&Result<T, String>) -> Duration,
    ) -> Answer<T> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = all.get(id).filter(|known| known.counts(provider, again)) {
            return known.look.clone();
        }
        let until = Arc::new(OnceLock::new());
        let known = Known {
            provider: Arc::downgrade(provider),
            until: Arc::clone(&until),
            look: async move {
                let answer = look.await;
                until.get_or_init(|| Instant::now() + fresh(&answer));
                answer
            }
            .boxed()
            .shared(),
        };
        let look = known.look.clone();
        all.insert(id.into(), known);
        look
    }
}

/// Whether a provider's program starts. The error says why the provider could not tell.
pub struct Presence {
    pub provider: String,
    pub is_there: Result<bool, String>,
}

#[derive(Default)]
pub struct Installations {
    looks: Looks<Installation>,
    present: Looks<bool>,
}

impl Installations {
    /// `None` if there is nothing to install. `again` looks even if an answer is still fresh. The
    /// error says that there is no such provider.
    pub async fn inspect(
        &self,
        catalogs: &Catalogs,
        id: &str,
        again: bool,
    ) -> Result<Option<(Pages, Look)>, String> {
        let provider = catalogs.provider(id).ok_or_else(|| unknown(id))?;
        let Some(pages) = provider.pages() else {
            return Ok(None);
        };
        let own = Arc::clone(&provider);
        let look = async move {
            match tokio::time::timeout(LOOK_LIMIT, own.inspect()).await {
                Ok(look) => look.map_err(|error| error.to_string()),
                Err(_) => Err(format!("Timed out after {}ms", LOOK_LIMIT.as_millis())),
            }
        };
        let look = self.looks.look(id, &provider, again, look, |_| FRESH);
        Ok(Some((pages, look.await)))
    }

    /// Looks for the programs of all providers that are switched on.
    pub async fn present(&self, catalogs: &Catalogs, again: bool) -> Vec<Presence> {
        let providers = catalogs.providers();
        let used = providers.iter().filter(|(_, one)| !one.about().disabled);
        let all = used.map(|(id, provider)| async move {
            Presence {
                provider: id.clone(),
                is_there: self.is_present(id, provider, again).await,
            }
        });
        join_all(all).await
    }

    /// Refuses a provider whose program is not there.
    pub async fn need(&self, catalogs: &Catalogs, id: &str) -> Result<(), String> {
        let provider = catalogs.provider(id);
        let provider = provider.filter(|provider| !provider.about().disabled);
        let provider =
            provider.ok_or_else(|| format!("No client registered for provider '{id}'"))?;
        match self.is_present(id, &provider, false).await {
            Ok(true) => Ok(()),
            _ => Err(format!(
                "Provider '{id}' is not available. Please ensure the CLI is installed."
            )),
        }
    }

    fn is_present(&self, id: &str, provider: &Arc<dyn Provider>, again: bool) -> Answer<bool> {
        let own = Arc::clone(provider);
        let look = async move { own.is_there().await.map_err(|error| error.to_string()) };
        let fresh = |answer: &Result<bool, String>| match answer {
            Ok(_) => PRESENT_FRESH,
            Err(_) => FAILURE_FRESH,
        };
        self.present.look(id, provider, again, look, fresh)
    }
}

/// All that this daemon finds of a provider, which is asked again for it.
pub async fn report(catalogs: &Arc<Catalogs>, id: &str) -> String {
    let Some(provider) = catalogs.provider(id) else {
        return format!("{id}\n  Error: {}", unknown(id));
    };
    let label = provider.about().label;
    let own = async {
        match tokio::time::timeout(LIMIT, provider.report()).await {
            Ok(Some(report)) => report,
            Ok(None) => format!("{label}\n  Diagnostic: No diagnostic available"),
            Err(_) => {
                let limit = LIMIT.as_millis();
                format!("{label}\n  Error: Timed out collecting {label} diagnostic after {limit}ms")
            }
        }
    };
    let (own, offered) = tokio::join!(own, catalogs.ask_again(id));
    let (models, status) = match offered {
        Some(Offered::Ready { catalog, .. }) => (catalog.models.len().to_string(), "Ready".into()),
        Some(Offered::Broken(error)) => ("—".into(), format!("Error: {error}")),
        Some(Offered::Loading) => ("—".into(), "Loading".into()),
        Some(Offered::Missing) | None => ("—".into(), "Unavailable".to_owned()),
    };
    format!("{own}\n  Models: {models}\n  Status: {status}")
}

fn unknown(id: &str) -> String {
    format!("Provider {id} is not configured")
}
