//! Which workspaces a client shows, and which of them its user looks at.

use std::collections::HashSet;

use paseo_protocol::SessionEventSubscription as Event;

use super::Outbox;
use crate::workspaces::Looker;

/// What some clients show.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Looks {
    /// The ids of the workspaces in their lists.
    pub shown: HashSet<String>,
    /// They want to hear about every checkout.
    pub all_checkouts: bool,
    /// The agents that somebody follows or has on the screen.
    pub agents: HashSet<String>,
    /// The terminals that somebody has on the screen.
    pub terminals: HashSet<String>,
}

impl Looks {
    pub fn is_empty(&self) -> bool {
        self.shown.is_empty() && !self.all_checkouts
    }
}

impl Outbox {
    /// This client may look at other workspaces than before.
    pub fn looks_elsewhere(&self) {
        self.looks.notify_one();
    }

    /// The user of this connection, as one who looks at folders.
    pub fn looker(&self) -> Looker {
        Looker::Client(self.id)
    }

    /// Adds what this client shows. One that wants no news of workspaces shows none.
    pub fn add_looks(&self, looks: &mut Looks) {
        let wanted = self.wanted();
        let mut events = wanted.events.iter().flat_map(|(_, events)| events);
        let all = events.any(|event| *event == Event::CheckoutStatusUpdate);
        if wanted.workspaces.is_empty() && !all {
            return;
        }
        looks.all_checkouts |= all;
        for list in &wanted.workspaces {
            looks.shown.extend(list.told.keys().cloned());
        }
        for (_, agents) in &wanted.timelines {
            looks.agents.extend(agents.iter().cloned());
        }
        let focused = wanted.presence.as_ref();
        looks
            .agents
            .extend(focused.and_then(|presence| presence.agent.clone()));
        looks
            .terminals
            .extend(focused.and_then(|presence| presence.terminal.clone()));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::connections::provider_requests::Form;
    use crate::connections::sessions::Session;
    use crate::updates::Updates;
    use crate::workspaces::Filter;

    #[test]
    fn a_client_without_news_of_workspaces_looks_at_none() {
        let client = Outbox::new(&Updates::default(), Session::of("c"), Form::default());
        client
            .0
            .follow_timelines("t".into(), HashSet::from(["a".into()]));
        let looks = || {
            let mut looks = Looks::default();
            client.0.add_looks(&mut looks);
            looks
        };
        assert_eq!(looks(), Looks::default());
        client
            .0
            .follow_workspaces("w".into(), Filter::default(), None, HashMap::new());
        assert_eq!(looks().agents, HashSet::from(["a".into()]));
        assert!(looks().is_empty());
        client.0.release("w");
        let events = vec![Event::CheckoutStatusUpdate];
        client.0.follow_events("e".into(), events, false);
        assert!(looks().all_checkouts);
    }
}
