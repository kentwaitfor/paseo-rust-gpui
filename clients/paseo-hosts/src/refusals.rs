//! Which host the sheet is about that says why a daemon refuses the app. It opens by itself for the
//! host that the user looks at, once for each time that the host refuses.

use std::collections::BTreeMap;

use crate::ServerId;

/// Counts how often a host began to refuse the app, or gave another reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
struct Episode(usize);

#[derive(Debug)]
struct Refused<Why> {
    /// Nothing while the app tries again.
    why: Option<Why>,
    episode: Episode,
    dismissed: Option<Episode>,
}

/// What the user did in the sheet, and how far that got.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Attempt {
    Running(ServerId),
    /// The daemon did not answer.
    Failed(ServerId),
}

/// The hosts that refuse the app. `Why` is what their daemons said.
#[derive(Debug)]
pub struct Refusals<Why> {
    hosts: BTreeMap<ServerId, Refused<Why>>,
    /// The user asked for the sheet of this host.
    asked: Option<(ServerId, Episode)>,
    attempt: Option<Attempt>,
}

impl<Why> Default for Refusals<Why> {
    fn default() -> Self {
        Self {
            hosts: BTreeMap::new(),
            asked: None,
            attempt: None,
        }
    }
}

impl<Why: PartialEq> Refusals<Why> {
    /// The daemon refuses the app. It can say so again and again.
    pub fn refused(&mut self, host: &ServerId, why: Why) {
        let own = self.hosts.entry(host.clone()).or_insert(Refused {
            why: None,
            episode: Episode::default(),
            dismissed: None,
        });
        if own.why.as_ref() != Some(&why) {
            own.why = Some(why);
            own.episode = Episode(own.episode.0 + 1);
        }
        self.end_failure(host);
    }

    pub fn connected(&mut self, host: &ServerId) {
        self.try_anew(host);
        self.end_failure(host);
        self.asked.take_if(|(asked, _)| asked == host);
    }

    /// The user wants to try again. If the daemon says the same, it counts as new.
    pub fn try_anew(&mut self, host: &ServerId) {
        if let Some(own) = self.hosts.get_mut(host) {
            own.why = None;
        }
    }

    /// The app does not know the host any more.
    pub fn forget(&mut self, host: &ServerId) {
        self.connected(host);
        self.hosts.remove(host);
        if self.attempt == Some(Attempt::Running(host.clone())) {
            self.attempt = None;
        }
    }

    /// Forgets all hosts but these.
    pub fn keep(&mut self, is_known: impl Fn(&ServerId) -> bool) {
        let gone: Vec<_> = self
            .hosts
            .keys()
            .filter(|host| !is_known(host))
            .cloned()
            .collect();
        for host in gone {
            self.forget(&host);
        }
    }

    /// The user wants to see the sheet.
    pub fn ask(&mut self, host: &ServerId) {
        self.attempt
            .take_if(|attempt| matches!(attempt, Attempt::Failed(_)));
        if let Some(own) = self.hosts.get_mut(host) {
            own.dismissed = None;
            self.asked = Some((host.clone(), own.episode));
        }
    }

    pub fn dismiss(&mut self, host: &ServerId) {
        self.asked.take_if(|(asked, _)| asked == host);
        self.end_failure(host);
        if let Some(own) = self.hosts.get_mut(host) {
            own.dismissed = Some(own.episode);
        }
    }

    /// The sheet waits for what the daemon says now.
    pub fn begin(&mut self, host: &ServerId) {
        self.attempt = Some(Attempt::Running(host.clone()));
        self.try_anew(host);
    }

    /// The daemon did not answer. The sheet stays, to say so.
    pub fn fail(&mut self, host: &ServerId) {
        self.attempt = Some(Attempt::Failed(host.clone()));
    }

    /// The daemon answered. If it still refuses the app, the sheet stays also for a host that the
    /// user does not look at.
    pub fn end(&mut self, host: &ServerId) {
        self.attempt = None;
        let was_asked = self.asked.as_ref().is_some_and(|(asked, _)| asked == host);
        if was_asked {
            self.ask(host);
        }
    }

    fn end_failure(&mut self, host: &ServerId) {
        self.attempt
            .take_if(|attempt| *attempt == Attempt::Failed(host.clone()));
    }

    pub fn why(&self, host: &ServerId) -> Option<&Why> {
        self.hosts.get(host)?.why.as_ref()
    }

    /// The host that the sheet is about now, if there is one. `active` is the host that the user
    /// looks at.
    pub fn shown<'a>(&'a self, active: Option<&'a ServerId>) -> Option<&'a ServerId> {
        if let Some(Attempt::Running(host) | Attempt::Failed(host)) = &self.attempt {
            return Some(host);
        }
        let refused = |host: &ServerId| self.hosts.get(host).filter(|own| own.why.is_some());
        let asked = self
            .asked
            .as_ref()
            .filter(|(host, episode)| refused(host).is_some_and(|own| own.episode == *episode));
        let asked = asked.map(|(host, _)| host);
        asked.or_else(|| {
            active
                .filter(|host| refused(host).is_some_and(|own| own.dismissed != Some(own.episode)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> ServerId {
        ServerId::new(text).unwrap()
    }

    #[test]
    fn it_opens_once_for_the_host_that_the_user_looks_at() {
        let (one, two) = (id("one"), id("two"));
        let mut own = Refusals::default();
        own.refused(&one, "no");
        assert_eq!(own.shown(None), None);
        assert_eq!(own.shown(Some(&two)), None);
        assert_eq!(own.shown(Some(&one)), Some(&one));
        own.dismiss(&one);
        own.refused(&one, "no");
        assert_eq!(own.shown(Some(&one)), None);
        own.refused(&one, "never");
        assert_eq!(own.shown(Some(&one)), Some(&one), "another reason");

        own.dismiss(&one);
        own.try_anew(&one);
        assert_eq!(own.shown(Some(&one)), None);
        own.refused(&one, "never");
        assert_eq!(own.shown(Some(&one)), Some(&one), "the user tried again");
        own.connected(&one);
        assert_eq!(own.shown(Some(&one)), None);
    }

    #[test]
    fn the_user_can_ask_for_it() {
        let (one, two) = (id("one"), id("two"));
        let mut own = Refusals::default();
        own.ask(&one);
        assert_eq!(own.shown(None), None, "nobody refused");
        own.refused(&one, "no");
        own.refused(&two, "no");
        own.dismiss(&one);
        own.ask(&one);
        assert_eq!(own.shown(Some(&two)), Some(&one));
        own.dismiss(&one);
        assert_eq!(own.shown(Some(&two)), Some(&two));
    }

    #[test]
    fn it_stays_while_the_app_tries() {
        let one = id("one");
        let mut own = Refusals::default();
        own.refused(&one, "no");
        own.ask(&one);
        own.begin(&one);
        assert_eq!(own.why(&one), None);
        assert_eq!(own.shown(None), Some(&one));
        own.refused(&one, "wrong");
        own.end(&one);
        assert_eq!(own.shown(None), Some(&one), "the user asked for it");

        own.begin(&one);
        own.fail(&one);
        assert_eq!(own.shown(None), Some(&one));
        own.connected(&one);
        assert_eq!(own.shown(Some(&one)), None);

        own.refused(&one, "no");
        own.begin(&one);
        own.forget(&one);
        assert_eq!(own.shown(Some(&one)), None);
    }
}
