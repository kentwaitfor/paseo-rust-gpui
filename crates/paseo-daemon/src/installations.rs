//! Whether the programs of the providers are installed, and what people who look for a fault can
//! read about them. Nothing here goes online or installs anything.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use tokio::time::Instant;

use crate::catalogs::{Catalogs, LIMIT, Offered};
use crate::providers::{Installation, Pages, Provider};

/// How long a provider may look for its program.
const LOOK_LIMIT: Duration = Duration::from_secs(20);
/// For so long an answer counts, also if it was a failure.
const FRESH: Duration = Duration::from_secs(30);

/// The text says why a provider could not look.
pub type Look = Result<Installation, String>;

struct Known {
    /// Other settings make another provider, which has to look by itself.
    provider: Weak<dyn Provider>,
    look: Shared<BoxFuture<'static, Look>>,
    done: Arc<OnceLock<Instant>>,
}

impl Known {
    fn counts(&self, provider: &Arc<dyn Provider>, again: bool) -> bool {
        let is_same = std::ptr::addr_eq(self.provider.as_ptr(), Arc::as_ptr(provider));
        let done = self.done.get();
        is_same && done.is_none_or(|done| !again && done.elapsed() < FRESH)
    }
}

#[derive(Default)]
pub struct Installations {
    known: Mutex<HashMap<String, Known>>,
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
        Ok(Some((pages, self.look(id, provider, again).await)))
    }

    fn look(
        &self,
        id: &str,
        provider: Arc<dyn Provider>,
        again: bool,
    ) -> Shared<BoxFuture<'static, Look>> {
        let mut all = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = all.get(id).filter(|known| known.counts(&provider, again)) {
            return known.look.clone();
        }
        let done = Arc::new(OnceLock::new());
        let known = Known {
            provider: Arc::downgrade(&provider),
            done: Arc::clone(&done),
            look: async move {
                let look = tokio::time::timeout(LOOK_LIMIT, provider.inspect()).await;
                done.get_or_init(Instant::now);
                match look {
                    Ok(look) => look.map_err(|error| error.to_string()),
                    Err(_) => Err(format!("Timed out after {}ms", LOOK_LIMIT.as_millis())),
                }
            }
            .boxed()
            .shared(),
        };
        let look = known.look.clone();
        all.insert(id.into(), known);
        look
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
