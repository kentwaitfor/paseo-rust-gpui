//! Whether the programs of the providers are installed, and what people who look for a fault can
//! read about them. Only what the user asks for goes online or updates a program.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared, join_all};
use tokio::time::Instant;

use crate::catalogs::{Catalogs, LIMIT, Offered};
use crate::program_updates::{ProgramUpdates, Started, cannot_update};
use crate::providers::{Installation, Pages, Provider};
use crate::updates::Updates;
use paseo_core::program_updates::{Check, Outcome, ProgramUpdate};

/// How long a provider may look for its program.
const LOOK_LIMIT: Duration = Duration::from_secs(20);
/// For so long an answer counts, also if it was a failure.
const FRESH: Duration = Duration::from_secs(30);
/// How long a provider may ask for its latest release.
const CHECK_LIMIT: Duration = Duration::from_secs(25);
/// For so long it counts whether a program is the latest one.
const CHECK_FRESH: Duration = Duration::from_secs(60 * 60);
/// For so long it counts whether a program starts.
const PRESENT_FRESH: Duration = Duration::from_secs(60);
const FAILURE_FRESH: Duration = Duration::from_secs(10);

/// The text says why a provider could not look.
pub type Look = Result<Installation, String>;

type Answer<T> = Shared<BoxFuture<'static, Result<T, String>>>;

struct Known<T> {
    /// Other settings make another provider, which has to look by itself.
    provider: Weak<dyn Provider>,
    /// What the answer depends on. Empty if there is nothing.
    about: Option<String>,
    look: Answer<T>,
    /// Until then the answer counts. Not known while somebody looks.
    until: Arc<OnceLock<Instant>>,
}

impl<T> Known<T> {
    fn counts(&self, provider: &Arc<dyn Provider>, about: Option<&str>, again: bool) -> bool {
        let is_same = std::ptr::addr_eq(self.provider.as_ptr(), Arc::as_ptr(provider));
        let until = self.until.get();
        let is_same = is_same && self.about.as_deref() == about;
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
        about: Option<&str>,
        again: bool,
        look: impl Future<Output = Result<T, String>> + Send + 'static,
        fresh: fn(&Result<T, String>) -> Duration,
    ) -> Answer<T> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = all
            .get(id)
            .filter(|known| known.counts(provider, about, again))
        {
            return known.look.clone();
        }
        let until = Arc::new(OnceLock::new());
        let known = Known {
            provider: Arc::downgrade(provider),
            about: about.map(Into::into),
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

    fn forget(&self, id: &str) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(id);
    }
}

/// What a provider says about its program without looking for it.
pub struct Found {
    pub pages: Pages,
    pub can_update: bool,
}

/// Whether a provider's program starts. The error says why the provider could not tell.
pub struct Presence {
    pub provider: String,
    pub is_there: Result<bool, String>,
}

pub struct Installations {
    looks: Looks<Installation>,
    checks: Looks<Check>,
    pub updates: ProgramUpdates,
    present: Looks<bool>,
}

impl Installations {
    pub fn new(updates: Arc<Updates>) -> Self {
        Self {
            looks: Looks::default(),
            checks: Looks::default(),
            present: Looks::default(),
            updates: ProgramUpdates::new(updates),
        }
    }

    /// `None` if there is nothing to install. `again` looks even if an answer is still fresh. The
    /// error says that there is no such provider.
    pub async fn inspect(
        &self,
        catalogs: &Catalogs,
        id: &str,
        again: bool,
    ) -> Result<Option<(Found, Look)>, String> {
        let provider = catalogs.provider(id).ok_or_else(|| unknown(id))?;
        let Some(pages) = provider.pages() else {
            return Ok(None);
        };
        let can_update = provider.updater().is_some();
        let look = self.look(id, &provider, again).await;
        Ok(Some((Found { pages, can_update }, look)))
    }

    async fn look(&self, id: &str, provider: &Arc<dyn Provider>, again: bool) -> Look {
        if again {
            self.updates.forget_failed(id);
        }
        let own = Arc::clone(provider);
        let look = async move {
            match tokio::time::timeout(LOOK_LIMIT, own.inspect()).await {
                Ok(look) => look.map_err(|error| error.to_string()),
                Err(_) => Err(format!("Timed out after {}ms", LOOK_LIMIT.as_millis())),
            }
        };
        self.looks
            .look(id, provider, None, again, look, |_| FRESH)
            .await
    }

    /// Asks online whether there is a newer version. `None` if the provider cannot do that. The inner error says why
    /// it did not work, the outer one that there is no such provider.
    pub async fn check(
        &self,
        catalogs: &Catalogs,
        id: &str,
        again: bool,
    ) -> Result<Option<Result<Check, String>>, String> {
        let provider = catalogs.provider(id).ok_or_else(|| unknown(id))?;
        if provider.checker().is_none() {
            return Ok(None);
        }
        let version = match self.look(id, &provider, again).await {
            Ok(Installation::Present { version }) => version,
            Ok(Installation::Missing) => {
                return Ok(Some(Ok(Check::Unknown("Not installed".into()))));
            }
            Err(error) => return Ok(Some(Err(error))),
        };
        let (own, installed) = (Arc::clone(&provider), version.clone());
        let look = async move {
            let nobody = || Err("The provider has no update check".to_owned());
            let checker = own.checker().map_or_else(nobody, Ok)?;
            match tokio::time::timeout(CHECK_LIMIT, checker.check(installed)).await {
                Ok(check) => check.map_err(|error| error.to_string()),
                Err(_) => Err(format!("Timed out after {}ms", CHECK_LIMIT.as_millis())),
            }
        };
        let fresh = |answer: &Result<Check, String>| match answer {
            Ok(Check::Current | Check::Available(_)) => CHECK_FRESH,
            Ok(Check::Unknown(_)) | Err(_) => FRESH,
        };
        let version = version.as_deref();
        let check = self.checks.look(id, &provider, version, again, look, fresh);
        Ok(Some(check.await))
    }

    /// Runs the updater of a provider's program, unless it runs already. It goes on without the client that asked.
    pub fn update(
        self: &Arc<Self>,
        catalogs: &Arc<Catalogs>,
        id: &str,
    ) -> Result<ProgramUpdate, String> {
        self.forget_presence(id);
        if let (Some(last), _) = self.updates.of(id)
            && last.is_running()
        {
            return Ok(last);
        }
        let provider = catalogs.provider(id).ok_or_else(|| unknown(id))?;
        if provider.updater().is_none() {
            return Err(cannot_update(id));
        }
        let update = match self.updates.start(id) {
            Started::New(update) => update,
            Started::Already(running) => return Ok(running),
        };
        let (this, catalogs, id) = (Arc::clone(self), Arc::clone(catalogs), id.to_owned());
        tokio::spawn(async move {
            let outcome = this.updates.run(&id, &*provider).await;
            let is_new = matches!(outcome, Outcome::Succeeded(_));
            if is_new {
                this.looks.forget(&id);
                this.checks.forget(&id);
            }
            this.updates.end(&id, outcome);
            if is_new {
                catalogs.refresh(&None, Some(vec![id])).await;
            }
        });
        Ok(update)
    }

    /// The next one who wants to know whether the program starts has to look.
    pub fn forget_presence(&self, id: &str) {
        self.present.forget(id);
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
        self.present.look(id, provider, None, again, look, fresh)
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

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use indexmap::IndexMap;
    use paseo_core::agents::{About, Catalog};
    use paseo_core::program_updates::{Operation, Outcome};
    use tokio::sync::Notify;

    use super::*;
    use crate::catalogs::Known;
    use crate::providers::{Checker, Opened, Opening, ProviderError, Report, Stop, Updater};

    /// Its program tells the version in here, and its latest release is always `2.0.0`.
    #[derive(Default)]
    struct Program {
        version: Mutex<String>,
        checks: AtomicUsize,
        is_offline: AtomicBool,
        is_deaf: AtomicBool,
        /// Its updater waits for this.
        go: Notify,
    }

    impl Provider for Program {
        fn about(&self) -> About {
            About::default()
        }

        fn catalog<'a>(
            &'a self,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
            Box::pin(async { Ok(None) })
        }

        fn open(&self, _: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
            unreachable!()
        }

        fn inspect(&self) -> BoxFuture<'_, Result<Installation, ProviderError>> {
            let version = Some(self.version.lock().unwrap().clone());
            Box::pin(async { Ok(Installation::Present { version }) })
        }

        fn checker(&self) -> Option<&dyn Checker> {
            Some(self)
        }

        fn updater(&self) -> Option<&dyn Updater> {
            Some(self)
        }
    }

    impl Checker for Program {
        fn check(&self, installed: Option<String>) -> BoxFuture<'_, Result<Check, ProviderError>> {
            self.checks.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                if self.is_deaf.load(Ordering::SeqCst) {
                    pending::<()>().await;
                }
                match self.is_offline.load(Ordering::SeqCst) {
                    true => Err(ProviderError("fetch failed".into())),
                    false => Ok(paseo_core::program_updates::compare(
                        installed.as_deref(),
                        "2.0.0",
                    )),
                }
            })
        }
    }

    impl Updater for Program {
        fn update<'a>(
            &'a self,
            _: Report<'a>,
            stop: Stop,
        ) -> BoxFuture<'a, Result<Outcome, ProviderError>> {
            Box::pin(async move {
                tokio::select! {
                    () = self.go.notified() => {
                        *self.version.lock().unwrap() = "2.0.0".into();
                        Ok(Outcome::Succeeded("Done.".into()))
                    }
                    () = stop => Err(ProviderError("stopped".into())),
                }
            })
        }
    }

    struct Test {
        program: Arc<Program>,
        catalogs: Arc<Catalogs>,
        installations: Arc<Installations>,
    }

    impl Test {
        fn new() -> Self {
            let program = Arc::new(Program {
                version: Mutex::new("1.0.0".into()),
                ..Program::default()
            });
            let provider: Arc<dyn Provider> = Arc::clone(&program) as _;
            let known = Known::new(IndexMap::from([("p".to_owned(), provider)]));
            Self {
                program,
                catalogs: Arc::new(Catalogs::new(known, "/".into(), Arc::default())),
                installations: Arc::new(Installations::new(Arc::default())),
            }
        }

        async fn check(&self, again: bool) -> Result<Check, String> {
            let check = self.installations.check(&self.catalogs, "p", again).await;
            check.unwrap().unwrap()
        }

        fn checks(&self) -> usize {
            self.program.checks.load(Ordering::SeqCst)
        }

        fn update(&self) -> Operation {
            let update = self.installations.update(&self.catalogs, "p");
            update.unwrap().operation
        }

        async fn ended(&self) -> Outcome {
            loop {
                let (update, _) = self.installations.updates.of("p");
                if let Some((_, outcome)) = update.unwrap().operation.ended {
                    return outcome;
                }
                tokio::task::yield_now().await;
            }
        }
    }

    async fn after(seconds: u64) {
        tokio::time::advance(Duration::from_secs(seconds)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn asks_for_the_latest_release_only_now_and_then() {
        let test = Test::new();
        let newer = Ok(Check::Available("2.0.0".into()));
        assert_eq!(test.check(false).await, newer);
        after(59 * 60).await;
        assert_eq!(test.check(false).await, newer);
        assert_eq!(test.checks(), 1);
        after(2 * 60).await;
        assert_eq!(test.check(false).await, newer);
        assert_eq!(test.checks(), 2);
        assert_eq!(test.check(true).await, newer);
        assert_eq!(test.checks(), 3);
        // An answer is about one version.
        *test.program.version.lock().unwrap() = "2.0.0".into();
        after(31).await;
        assert_eq!(test.check(false).await, Ok(Check::Current));
        assert_eq!(test.checks(), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn asks_again_soon_after_a_failure() {
        let test = Test::new();
        test.program.is_offline.store(true, Ordering::SeqCst);
        assert_eq!(test.check(false).await, Err("fetch failed".into()));
        test.program.is_offline.store(false, Ordering::SeqCst);
        test.program.is_deaf.store(true, Ordering::SeqCst);
        assert_eq!(test.check(false).await, Err("fetch failed".into()));
        after(31).await;
        let late = Err("Timed out after 25000ms".into());
        assert_eq!(test.check(false).await, late);
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_makes_older_answers_worthless() {
        let test = Test::new();
        let newer = Ok(Check::Available("2.0.0".into()));
        assert_eq!(test.check(false).await, newer);
        let id = test.update().id;
        assert_eq!(test.update().id, id);
        test.program.go.notify_one();
        assert_eq!(test.ended().await, Outcome::Succeeded("Done.".into()));
        assert_eq!(test.check(false).await, Ok(Check::Current));
        assert_ne!(test.update().id, id);
    }

    #[tokio::test(start_paused = true)]
    async fn updaters_end_with_the_daemon() {
        let test = Test::new();
        test.installations.updates.stop().await;
        test.update();
        assert_eq!(test.ended().await, Outcome::Failed("stopped".into()));
        test.installations.updates.stop().await;
    }
}
