//! The agent profiles of a daemon. They are a part of its settings.

use gpui::{App, Entity, Task, WeakEntity, Window};
use jiff::Timestamp;
use paseo_composer::profiles;
use paseo_composer::profiles::roster::Change;
use paseo_composer::{Available, Setup};
use paseo_network::Client;
use paseo_profiles_view::{ProfileStore, ProfilesPage};
use paseo_protocol::AgentProfile;
use paseo_screens::{Answer, Screens};

use crate::daemon::{available, why};
use crate::project_config::Remote;
use crate::say;

/// It has the form of Paseo's.
pub(crate) fn new_id() -> String {
    let now = u64::try_from(Timestamp::now().as_millisecond()).unwrap_or_default();
    let (random, _) = uuid::Uuid::new_v4().as_u64_pair();
    format!("agent_profile_{}_{}", base36(now), base36(random))
}

fn base36(mut number: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut digits = Vec::new();
    loop {
        digits.push(char::from(DIGITS[(number % 36) as usize]));
        number /= 36;
        if number == 0 {
            break;
        }
    }
    digits.iter().rev().collect()
}

pub(crate) fn add(client: &Client, profile: AgentProfile) -> Answer<bool> {
    let client = client.clone();
    Box::pin(async move {
        let add = |config: &_| Some(profiles::add(profile, config));
        client.change_daemon_config(add).await
    })
}

pub(crate) fn remove(client: &Client, id: &str) -> Answer<bool> {
    let (client, id) = (client.clone(), id.to_owned());
    Box::pin(async move {
        let remove = move |config: &_| profiles::remove(&id, config);
        client.change_daemon_config(remove).await
    })
}

impl ProfileStore for Remote {
    fn new_id(&self) -> String {
        new_id()
    }

    fn change(&self, change: Change, cx: &App) -> Task<Result<bool, String>> {
        let client = self.0.clone();
        cx.spawn(async move |_| {
            let written = client.change_daemon_config(|config| change.patch(config));
            written.await.map_err(why)
        })
    }

    fn options(&self, setup: Setup, cx: &App) -> Task<Result<Available, String>> {
        let client = self.0.clone();
        cx.spawn(async move |_| available(&client, setup).await.map_err(why))
    }

    fn look_again(&self, provider: &str, cx: &App) -> Task<Result<(), String>> {
        let (client, provider) = (self.0.clone(), provider.to_owned());
        cx.spawn(async move |_| client.retry_provider("", provider).await.map_err(why))
    }
}

/// Shows the profiles of a daemon and what they can be made of on the page in the settings, as long
/// as the task is kept.
pub(crate) fn show(client: &Client, page: &Entity<ProfilesPage>, cx: &mut App) -> Task<()> {
    let store = std::rc::Rc::new(Remote(client.clone()));
    page.update(cx, |page, cx| page.set_store(Some(store), cx));
    let mut settings = client.daemon_config();
    let page = page.downgrade();
    cx.spawn(async move |cx| {
        // They may be known already.
        let mut next = Some(settings.shown());
        while let Some(shown) = next {
            let kept = shown.config.as_ref();
            let kept = kept.map(|config| config.agent_profiles.clone().unwrap_or_default());
            let told = page.update(cx, |page, cx| page.set_profiles(kept, cx));
            if told.is_err() {
                break;
            }
            next = settings.changed().await;
        }
    })
}

/// Tells the screens which profiles there are, as long as the task is kept.
pub(crate) fn follow(
    client: &Client,
    screens: &WeakEntity<Screens>,
    window: &Window,
    cx: &App,
) -> Task<()> {
    let (mut settings, screens) = (client.daemon_config(), screens.clone());
    window.spawn(cx, async move |cx| {
        // They may be known already.
        let mut next = Some(settings.shown());
        while let Some(shown) = next {
            let kept = shown.config.as_ref();
            let kept = kept.map(|config| config.agent_profiles.clone().unwrap_or_default());
            // There may be no window any more.
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.follow_profiles(kept, window, cx);
            });
            next = settings.changed().await;
        }
    })
}

/// Tells the screens which providers the daemon has for no folder, as long as the task is kept.
pub(crate) fn follow_providers(
    client: &Client,
    screens: &WeakEntity<Screens>,
    window: &Window,
    cx: &App,
) -> Task<()> {
    let (mut providers, screens) = (client.providers(None), screens.clone());
    window.spawn(cx, async move |cx| {
        while let Some(told) = providers.changed().await {
            match told {
                Ok(catalog) => {
                    // There may be no window any more.
                    let _ = screens.update_in(cx, |screens, window, cx| {
                        screens.follow_host_providers(catalog, window, cx);
                    });
                }
                Err(why) => say(&format!("The daemon did not tell its providers: {why}")),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_looks_like_those_of_paseo() {
        assert_eq!(base36(0), "0");
        assert_eq!(base36(36 * 36 + 35), "10z");
        let id = new_id();
        let parts: Vec<_> = id.split('_').collect();
        assert_eq!((parts.len(), parts[0], parts[1]), (4, "agent", "profile"));
        assert_ne!(new_id(), id);
    }
}
