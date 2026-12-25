//! The agent profiles of a daemon. They are a part of its settings.

use gpui::{App, Task, WeakEntity, Window};
use jiff::Timestamp;
use paseo_composer::profiles;
use paseo_network::Client;
use paseo_protocol::AgentProfile;
use paseo_screens::{Answer, Screens};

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
