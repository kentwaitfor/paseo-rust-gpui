//! Attaches what the links in a text point at.
//!
//! The owner of the text calls [`Follow::look`] after each change, waits for [`REST`] if it is told
//! to, and calls [`Follow::begin`] then. All links that are looked up together are attached in the
//! order of the text, whichever answer comes first.

use std::collections::{BTreeSet, VecDeque};
use std::time::Duration;

use paseo_client::references::{Found, Reference};

/// So long after the last change of the links, they are looked up.
pub const REST: Duration = Duration::from_millis(300);

/// Where the links are looked up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Place {
    host: String,
    folder: String,
    remote: Option<String>,
}

/// What there is now.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub host: String,
    pub folder: String,
    pub remote: Option<String>,
    pub is_connected: bool,
    /// What the links in the text point at.
    pub linked: Vec<Reference>,
    /// What goes with the text already.
    pub attached: BTreeSet<Reference>,
}

/// What to do after a look or an answer.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// These go with the text now.
    pub attach: Vec<Found>,
    pub timer: Timer,
}

/// What becomes of the timer that ends with [`Follow::begin`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Timer {
    /// It is as it was.
    #[default]
    Same,
    /// It starts from the beginning.
    Start,
    Stop,
}

/// One of the links that are looked up together.
#[derive(Debug)]
struct Wanted {
    reference: Reference,
    /// `None` as long as the answer is not there.
    outcome: Option<Option<Found>>,
}

/// Links that are looked up together. Those at the front go when their outcome is known.
#[derive(Debug)]
struct Batch {
    /// All that it began with.
    links: Vec<Reference>,
    wanted: VecDeque<Wanted>,
    place: Place,
    /// Nothing else was linked or attached since it began.
    is_newest: bool,
}

/// Follows the links of one text.
#[derive(Debug, Default)]
pub struct Follow {
    seen: Seen,
    /// The user took them away, so they don't come back.
    refused: BTreeSet<Reference>,
    /// They wait for a rest.
    waiting: Vec<Reference>,
    batches: Vec<Batch>,
}

impl Seen {
    fn place(&self) -> Place {
        Place {
            host: self.host.clone(),
            folder: self.folder.clone(),
            remote: self.remote.clone(),
        }
    }
}

impl Batch {
    fn drop_all(&mut self) {
        for wanted in &mut self.wanted {
            wanted.outcome = Some(None);
        }
    }

    fn is_open(&self, reference: Reference) -> bool {
        let mut wanted = self.wanted.iter();
        wanted.any(|one| one.reference == reference && one.outcome.is_none())
    }
}

impl Follow {
    /// Looks at what there is after a change of it.
    pub fn look(&mut self, seen: Seen) -> Step {
        let is_moved = !self.seen.folder.trim().is_empty()
            && !seen.folder.trim().is_empty()
            && (&self.seen.host, &self.seen.folder) != (&seen.host, &seen.folder);
        let before = (self.candidates(), self.seen.place(), self.seen.is_connected);
        self.seen = seen;
        let candidates = self.candidates();
        let now = (candidates, self.seen.place(), self.seen.is_connected);
        let has_changed = before != now;
        if has_changed {
            self.leave_newest(&now.0);
        }
        self.drop_pointless();
        let mut step = self.take_done();
        if !has_changed {
            return step;
        }
        if is_moved {
            // They came along from the other folder, and were not meant for this one.
            self.refused.extend(&self.seen.linked);
        }
        let had_timer = !self.waiting.is_empty();
        let attached: BTreeSet<_> = step.attach.iter().map(Found::reference).collect();
        self.waiting = self.candidates();
        self.waiting.retain(|reference| {
            let is_open = self.batches.iter().any(|batch| batch.is_open(*reference));
            !is_open && !attached.contains(reference)
        });
        if !self.seen.is_connected || self.seen.folder.trim().is_empty() {
            self.waiting.clear();
        }
        step.timer = match (self.waiting.is_empty(), had_timer) {
            (false, _) => Timer::Start,
            (true, true) => Timer::Stop,
            (true, false) => Timer::Same,
        };
        step
    }

    /// The timer is over. Each of these has to be searched by its number, and then
    /// [`Follow::answer`] gets what came of it.
    pub fn begin(&mut self) -> Vec<Reference> {
        let references = std::mem::take(&mut self.waiting);
        if !references.is_empty() {
            let wanted = references.iter().map(|reference| Wanted {
                reference: *reference,
                outcome: None,
            });
            self.batches.push(Batch {
                links: references.clone(),
                wanted: wanted.collect(),
                place: self.seen.place(),
                is_newest: true,
            });
        }
        references
    }

    /// `found` is everything that the search found, and empty if it failed.
    pub fn answer(&mut self, reference: Reference, found: &[Found]) -> Vec<Found> {
        self.drop_pointless();
        let found = found.iter().find(|one| one.reference() == reference);
        let wanted = self.batches.iter_mut().flat_map(|batch| &mut batch.wanted);
        for one in wanted.filter(|one| one.reference == reference && one.outcome.is_none()) {
            one.outcome = Some(found.cloned());
        }
        self.take_done().attach
    }

    /// The user took this away from the text.
    pub fn refuse(&mut self, reference: Reference) {
        self.refused.insert(reference);
    }

    /// Whether something can still be attached.
    pub fn is_busy(&self) -> bool {
        let mut wanted = self.batches.iter().flat_map(|batch| &batch.wanted);
        !self.waiting.is_empty() || wanted.any(|one| one.outcome.is_none())
    }

    /// What is linked but not attached.
    fn candidates(&self) -> Vec<Reference> {
        let linked = self.seen.linked.iter().copied();
        let is_wanted =
            |one: &Reference| !self.refused.contains(one) && !self.seen.attached.contains(one);
        linked.filter(is_wanted).collect()
    }

    /// The newest links have another order or others between them, so all of them have to be looked up
    /// together again. Those that only went away don't matter.
    fn leave_newest(&mut self, candidates: &[Reference]) {
        for batch in self.batches.iter_mut().filter(|batch| batch.is_newest) {
            batch.is_newest = false;
            let left = batch.links.iter().filter(|one| candidates.contains(one));
            if !left.eq(candidates) {
                batch.drop_all();
            }
        }
    }

    fn drop_pointless(&mut self) {
        let (seen, refused) = (&self.seen, &self.refused);
        let place = seen.place();
        for batch in &mut self.batches {
            let is_elsewhere = !seen.is_connected || batch.place != place;
            for wanted in &mut batch.wanted {
                let one = wanted.reference;
                let is_gone = !seen.linked.contains(&one) || refused.contains(&one);
                let is_there = wanted.outcome.is_none() && seen.attached.contains(&one);
                if is_elsewhere || is_gone || is_there {
                    wanted.outcome = Some(None);
                }
            }
        }
    }

    fn take_done(&mut self) -> Step {
        let mut attach = vec![];
        for batch in &mut self.batches {
            while let Some(one) = batch.wanted.pop_front_if(|one| one.outcome.is_some()) {
                attach.extend(one.outcome.flatten());
            }
        }
        self.batches.retain(|batch| !batch.wanted.is_empty());
        attach.retain(|found| !self.seen.attached.contains(&found.reference()));
        Step {
            attach,
            timer: Timer::Same,
        }
    }
}

#[cfg(test)]
mod tests {
    use paseo_client::references::Kind;

    use super::*;

    const PULL: Reference = change(101);
    const OTHER: Reference = change(202);
    const ISSUE: Reference = Reference {
        kind: Kind::Issue,
        number: 202,
    };

    const fn change(number: i64) -> Reference {
        let kind = Kind::ChangeRequest;
        Reference { kind, number }
    }

    /// The text of a message and what goes with it.
    #[derive(Default)]
    struct Desk {
        follow: Follow,
        seen: Seen,
        attached: Vec<Reference>,
    }

    impl Desk {
        fn new() -> Self {
            Self {
                seen: Seen {
                    folder: "/repo".into(),
                    is_connected: true,
                    ..Seen::default()
                },
                ..Self::default()
            }
        }

        fn look(&mut self) -> Timer {
            self.seen.attached = self.attached.iter().copied().collect();
            let step = self.follow.look(self.seen.clone());
            self.attach(&step.attach);
            step.timer
        }

        fn attach(&mut self, found: &[Found]) {
            if !found.is_empty() {
                self.attached.extend(found.iter().map(Found::reference));
                self.look();
            }
        }

        fn link(&mut self, linked: &[Reference]) -> Timer {
            self.seen.linked = linked.to_vec();
            self.look()
        }

        fn answer(&mut self, reference: Reference) {
            let all = [PULL, OTHER, ISSUE].map(found);
            let found = self.follow.answer(reference, &all);
            self.attach(&found);
        }
    }

    fn found(reference: Reference) -> Found {
        let kind = match reference.kind {
            Kind::Issue => "issue",
            Kind::ChangeRequest => "change_request",
        };
        let item = serde_json::json!({
            "kind": kind, "number": reference.number, "title": "Fix it",
            "url": "https://example.com", "body": null,
        });
        serde_json::from_value(item).expect("something that was found")
    }

    #[test]
    fn a_link_is_looked_up_after_a_rest() {
        let mut desk = Desk::new();
        assert_eq!(desk.link(&[PULL]), Timer::Start);
        assert!(desk.follow.is_busy());
        assert_eq!(desk.look(), Timer::Same);
        assert_eq!(desk.follow.begin(), [PULL]);
        desk.answer(PULL);
        assert_eq!(desk.attached, [PULL]);
        assert!(!desk.follow.is_busy());
    }

    #[test]
    fn nothing_is_attached_twice_or_against_the_users_will() {
        let mut desk = Desk::new();
        desk.attached = vec![PULL];
        assert_eq!(desk.link(&[PULL]), Timer::Same);
        desk.follow.refuse(PULL);
        desk.attached.clear();
        assert_eq!(desk.look(), Timer::Same);
        assert_eq!(desk.link(&[]), Timer::Same);
        assert_eq!(desk.link(&[PULL]), Timer::Same);
        assert!(!desk.follow.is_busy());
    }

    #[test]
    fn the_order_is_that_of_the_text() {
        let mut desk = Desk::new();
        desk.link(&[PULL, ISSUE]);
        desk.follow.begin();
        desk.answer(ISSUE);
        assert_eq!(desk.attached, []);
        desk.answer(PULL);
        assert_eq!(desk.attached, [PULL, ISSUE]);
    }

    #[test]
    fn a_later_link_waits_for_those_before_it() {
        let mut desk = Desk::new();
        desk.link(&[PULL]);
        desk.follow.begin();
        assert_eq!(desk.link(&[PULL, OTHER]), Timer::Start);
        assert_eq!(desk.follow.begin(), [PULL, OTHER]);
        desk.answer(OTHER);
        assert_eq!(desk.attached, []);
        assert!(desk.follow.is_busy());
        desk.answer(PULL);
        assert_eq!(desk.attached, [PULL, OTHER]);
    }

    #[test]
    fn another_order_counts_during_the_rest_and_after_it() {
        let mut desk = Desk::new();
        desk.link(&[PULL, OTHER]);
        assert_eq!(desk.link(&[OTHER, PULL]), Timer::Start);
        assert_eq!(desk.follow.begin(), [OTHER, PULL]);
        desk.link(&[PULL, OTHER]);
        desk.follow.begin();
        desk.answer(OTHER);
        assert_eq!(desk.attached, []);
        desk.answer(PULL);
        assert_eq!(desk.attached, [PULL, OTHER]);
    }

    #[test]
    fn a_link_that_goes_away_holds_nothing_up() {
        let mut desk = Desk::new();
        desk.link(&[PULL, OTHER]);
        desk.follow.begin();
        desk.answer(OTHER);
        assert_eq!(desk.link(&[OTHER]), Timer::Same);
        assert_eq!(desk.attached, [OTHER]);
        assert!(!desk.follow.is_busy());
    }

    #[test]
    fn an_answer_for_a_link_that_is_gone_attaches_nothing() {
        let mut desk = Desk::new();
        desk.link(&[PULL]);
        desk.follow.begin();
        assert_eq!(desk.link(&[]), Timer::Same);
        assert!(!desk.follow.is_busy());
        desk.answer(PULL);
        assert_eq!(desk.attached, []);
    }

    #[test]
    fn a_link_that_comes_back_is_looked_up_again() {
        let mut desk = Desk::new();
        desk.link(&[PULL]);
        desk.follow.begin();
        desk.link(&[]);
        assert_eq!(desk.link(&[PULL]), Timer::Start);
        assert_eq!(desk.link(&[]), Timer::Stop);
        assert_eq!(desk.link(&[PULL]), Timer::Start);
        assert_eq!(desk.follow.begin(), [PULL]);
        desk.answer(PULL);
        assert_eq!(desk.attached, [PULL]);
    }

    #[test]
    fn something_else_can_be_attached_meanwhile() {
        let mut desk = Desk::new();
        desk.link(&[PULL]);
        desk.follow.begin();
        desk.attached.push(ISSUE);
        assert_eq!(desk.look(), Timer::Same);
        assert!(desk.follow.is_busy());
        desk.answer(PULL);
        assert_eq!(desk.attached, [ISSUE, PULL]);
    }

    #[test]
    fn links_of_another_folder_stay_links() {
        let mut desk = Desk::new();
        desk.link(&[PULL]);
        desk.follow.begin();
        desk.seen.folder = "/elsewhere".into();
        assert_eq!(desk.look(), Timer::Same);
        desk.answer(PULL);
        assert_eq!(desk.attached, []);
        assert!(!desk.follow.is_busy());
    }

    #[test]
    fn links_wait_for_the_connection() {
        let mut desk = Desk::new();
        desk.seen.is_connected = false;
        assert_eq!(desk.link(&[PULL]), Timer::Same);
        desk.seen.is_connected = true;
        assert_eq!(desk.look(), Timer::Start);
    }
}
