//! The messages that wait for an agent, and when they reach it.
//!
//! Messages keep the order in which they came. News from other agents waits a moment, so that
//! several of them share a turn. What the user writes does not wait for that.

use std::time::{Duration, Instant};

use super::letters::Sender;

/// Messages from agents wait until none came for so long.
const QUIET: Duration = Duration::from_secs(2);
/// They never wait longer than this for quiet.
const LONGEST: Duration = Duration::from_secs(10);

pub trait Mail {
    fn id(&self) -> &str;
    /// `None` for the user.
    fn sender(&self) -> Option<&Sender>;
    /// Whether it begins with a command, which a provider only finds at the start.
    fn is_command(&self) -> bool;

    /// The mode that the agent changes to for it.
    fn mode(&self) -> Option<&str> {
        None
    }

    /// The agent moves to another provider for it.
    fn moves_agent(&self) -> bool {
        false
    }

    /// A command of the user cannot share a turn. Others cannot send one. Messages before a move
    /// were not meant for the new provider.
    fn goes_alone(&self) -> bool {
        self.moves_agent() || (self.sender().is_none() && self.is_command())
    }
}

/// How a message gets past the end of the running turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haste {
    /// It joins the turn.
    Join,
    /// It ends the turn and begins another one.
    Replace,
}

/// What the agent does at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    Idle,
    /// It has a turn. Not every provider takes messages into one.
    Runs {
        takes_more: bool,
    },
}

impl Haste {
    /// `None` if the message has to wait, because the provider takes nothing into the turn.
    pub fn if_possible(self, agent: Now) -> Option<Self> {
        let waits = self == Self::Join && agent == Now::Runs { takes_more: false };
        (!waits).then_some(self)
    }
}

#[derive(Debug, Clone)]
struct Slot<M> {
    mail: M,
    /// `None` if it waits for the end of the turn.
    haste: Option<Haste>,
    /// The user stopped the agent after it came.
    held: bool,
    /// The user wants it to go now, so it may end the turn of a provider that takes nothing in
    /// between.
    hurried: bool,
    /// Its time to wait for others is over.
    due: bool,
    /// It is on its way to the provider.
    leaving: bool,
}

impl<M: Mail> Slot<M> {
    fn hurry_of_user(&self) -> bool {
        self.haste.is_some() && (self.hurried || self.mail.sender().is_none())
    }

    fn calm(&mut self) {
        self.haste = None;
        self.hurried = false;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// More messages may come soon.
    Collecting,
    /// They go as soon as the agent has nothing to do.
    Waiting,
    /// The user stopped the agent, so they wait for the next message.
    Held,
}

#[derive(Debug, Clone)]
pub struct Mailbox<M> {
    slots: Vec<Slot<M>>,
    phase: Phase,
    /// When it is quiet, if nothing comes before.
    quiet: Option<Instant>,
    /// When the messages go although it is not quiet.
    latest: Option<Instant>,
}

/// Messages that go to the provider now, as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub ids: Vec<String>,
    pub way: Way,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// They begin a turn, because none is running.
    Begin,
    /// They join the running turn, or wait for its end if the provider does not take them.
    Join,
    /// They join the running turn, or replace it if the provider does not take them.
    JoinOrReplace,
    Replace,
}

/// What to do for the messages now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Next {
    pub release: Option<Release>,
    /// These no longer hurry.
    pub calmed: Vec<String>,
}

impl<M> Default for Mailbox<M> {
    fn default() -> Self {
        Self {
            slots: vec![],
            phase: Phase::Waiting,
            quiet: None,
            latest: None,
        }
    }
}

impl<M: Mail> Mailbox<M> {
    /// Takes a message. `true` if it is time for [`Mailbox::next`], and otherwise
    /// [`Mailbox::opens_at`] says when.
    pub fn add(&mut self, mail: M, haste: Option<Haste>, now: Instant, agent: Now) -> bool {
        self.add_at(self.slots.len(), mail, haste, now, agent)
    }

    /// Takes a message that goes before the first one that moves the agent.
    pub fn add_before_move(
        &mut self,
        mail: M,
        haste: Option<Haste>,
        now: Instant,
        agent: Now,
    ) -> bool {
        let moves = self.slots.iter().position(|slot| slot.mail.moves_agent());
        self.add_at(moves.unwrap_or(self.slots.len()), mail, haste, now, agent)
    }

    fn add_at(
        &mut self,
        place: usize,
        mail: M,
        haste: Option<Haste>,
        now: Instant,
        agent: Now,
    ) -> bool {
        let sender = mail.sender();
        let from_user = sender.is_none();
        let is_notice = matches!(sender, Some(Sender::Notice(..)));
        let slot = Slot {
            mail,
            haste,
            held: false,
            hurried: false,
            due: false,
            leaving: false,
        };
        self.slots.insert(place, slot);
        let waits_for_others = is_notice && haste != Some(Haste::Replace);
        if haste.is_some() && !waits_for_others {
            self.open();
            return true;
        }
        if from_user {
            return self.try_open(agent);
        }
        self.quiet = Some(now + QUIET);
        // The user's message goes at the end of the turn, and takes the others along.
        let user_waits =
            self.phase == Phase::Waiting && self.queued().any(|slot| slot.mail.sender().is_none());
        if self.phase == Phase::Collecting || (user_waits && self.latest.is_some()) {
            return false;
        }
        if !user_waits {
            self.phase = Phase::Collecting;
        }
        self.latest = Some(now + LONGEST);
        false
    }

    /// Puts messages back that waited when the daemon stopped, in their order.
    pub fn restore(&mut self, mail: impl IntoIterator<Item = (M, Option<Haste>, bool)>) {
        for (mail, haste, held) in mail {
            self.slots.push(Slot {
                mail,
                haste,
                held,
                hurried: false,
                due: true,
                leaving: false,
            });
        }
        if !self.slots.is_empty() && self.slots.iter().all(|slot| slot.held) {
            self.phase = Phase::Held;
        }
    }

    /// When messages that wait for others are due.
    pub fn opens_at(&self) -> Option<Instant> {
        let ends = [self.quiet, self.latest];
        ends.into_iter().flatten().min()
    }

    /// `true` if messages became due that can go now.
    pub fn check_time(&mut self, now: Instant, agent: Now) -> bool {
        self.opens_at().is_some_and(|at| at <= now) && self.try_open(agent)
    }

    /// `true` if some message can go now.
    fn try_open(&mut self, agent: Now) -> bool {
        self.open();
        let Now::Runs { takes_more } = agent else {
            return true;
        };
        let gets_in = |slot: &Slot<M>| match slot.haste {
            Some(Haste::Join) => takes_more || slot.hurry_of_user(),
            Some(Haste::Replace) => true,
            None => false,
        };
        self.queued().any(gets_in)
    }

    fn open(&mut self) {
        self.quiet = None;
        self.latest = None;
        self.phase = Phase::Waiting;
        for slot in &mut self.slots {
            slot.due = true;
        }
    }

    /// Whether messages go as soon as the agent has nothing to do.
    pub fn can_go(&self) -> bool {
        self.phase == Phase::Waiting && self.queued().next().is_some()
    }

    /// The agent's turn ended. `true` if messages begin another one now.
    pub fn turn_ended(&mut self) -> bool {
        let goes_on = self.can_go();
        if goes_on {
            self.open();
        }
        goes_on
    }

    /// Which messages the provider gets now.
    pub fn next(&mut self, agent: Now) -> Next {
        let running = agent != Now::Idle;
        let mut next = Next::default();
        let due: Vec<_> = (0..self.slots.len())
            .filter(|&at| self.slots[at].due && !self.slots[at].leaving)
            .collect();
        let hurries = |&at: &usize| self.slots[at].haste.is_some();
        let moves = |&at: &usize| self.slots[at].mail.moves_agent();
        // Only a move that hurries itself ends the turn.
        let blocked = due.first().is_some_and(|at| moves(at) && !hurries(at));
        if let Some(last) = due.iter().rposition(hurries).filter(|_| !blocked) {
            // They do not get past others that came before them.
            let first = &due[..=last];
            let replaces = |&at: &usize| self.slots[at].haste == Some(Haste::Replace);
            let replaces = first.iter().any(replaces);
            let of_user = first.iter().any(|&at| self.slots[at].hurry_of_user());
            // An agent cannot make the user's messages go into a turn that they wait for.
            let stays = |at: usize| {
                let slot = &self.slots[at];
                running && !of_user && slot.mail.sender().is_none() && slot.haste.is_none()
            };
            // Nor do they get past a move, which is the only one to go if it comes first.
            let end = match first.iter().position(moves) {
                Some(0) => 1,
                Some(place) => place,
                None => first.len(),
            };
            let go = first[..end].iter().copied().filter(|&at| !stays(at));
            let go: Vec<_> = go.collect();
            let is_move = go.first().is_some_and(moves);
            let way = match (running, replaces || is_move, of_user) {
                (false, _, _) => Way::Begin,
                (true, true, _) => Way::Replace,
                (true, false, true) => Way::JoinOrReplace,
                (true, false, false) => Way::Join,
            };
            if go.is_empty() {
                return next;
            }
            if way == Way::Join && agent == (Now::Runs { takes_more: false }) {
                next.calmed = self.calm(&go);
            } else {
                let group = self.group(&go);
                let later: Vec<_> = first
                    .iter()
                    .copied()
                    .filter(|at| !group.contains(at))
                    .collect();
                next.calmed = self.calm(&later);
                next.release = Some(self.release(group, way));
                return next;
            }
        }
        if self.phase == Phase::Waiting && !running {
            let group = self.group(&due);
            if !group.is_empty() {
                next.release = Some(self.release(group, Way::Begin));
            }
        }
        next
    }

    /// Those of the messages that the provider gets together.
    fn group<'a>(&self, places: &'a [usize]) -> &'a [usize] {
        let alone = |&at: &usize| self.slots[at].mail.goes_alone();
        let count = match places.iter().position(alone) {
            Some(0) => 1,
            Some(count) => count,
            None => places.len(),
        };
        // Those before a change of the mode were not meant for the new one.
        let mut mode = None;
        let changes = |(index, &at): (usize, &usize)| {
            let new = self.slots[at].mail.mode();
            let changes = index > 0 && new.is_some() && new != mode;
            mode = mode.or(new);
            changes
        };
        let same = places[..count].iter().enumerate().position(changes);
        &places[..same.unwrap_or(count)]
    }

    fn release(&self, places: &[usize], way: Way) -> Release {
        let ids = places.iter().map(|&at| self.slots[at].mail.id().to_owned());
        Release {
            ids: ids.collect(),
            way,
        }
    }

    /// Returns the ids of those that hurried until now.
    fn calm(&mut self, places: &[usize]) -> Vec<String> {
        let mut calmed = vec![];
        for &at in places {
            let slot = &mut self.slots[at];
            if slot.haste.is_some() {
                slot.calm();
                calmed.push(slot.mail.id().to_owned());
            }
        }
        calmed
    }

    /// The provider did not take these messages into its turn, so they wait for its end.
    pub fn calm_down(&mut self, ids: &[&str]) {
        for slot in self.slots_of(ids) {
            slot.calm();
        }
    }

    /// A waiting message and those before it go now. Returns their ids. `None` if there is no
    /// such message.
    pub fn hurry(&mut self, id: &str, haste: Haste) -> Option<Vec<String>> {
        let last = self.slots.iter().position(|slot| slot.mail.id() == id)?;
        let mut hurried = vec![];
        for slot in self.slots[..=last].iter_mut().filter(|slot| !slot.leaving) {
            slot.haste = Some(haste);
            slot.held = false;
            slot.hurried = true;
            hurried.push(slot.mail.id().to_owned());
        }
        self.open();
        Some(hurried)
    }

    /// The user stopped the agent. `true` if messages wait for the next one now.
    pub fn hold(&mut self) -> bool {
        if self.slots.is_empty() {
            return false;
        }
        self.phase = Phase::Held;
        self.quiet = None;
        self.latest = None;
        for slot in &mut self.slots {
            slot.calm();
            slot.held = true;
            slot.due = false;
        }
        true
    }

    /// A turn began that the user wants after a stop, so the messages go at its end. `true` if
    /// they were held until now.
    pub fn let_go(&mut self) -> bool {
        let held = self.phase == Phase::Held || self.slots.iter().any(|slot| slot.held);
        if held {
            for slot in &mut self.slots {
                slot.held = false;
            }
            self.phase = Phase::Waiting;
        }
        held
    }

    /// The provider is getting these messages.
    pub fn leave(&mut self, ids: &[&str]) {
        for slot in self.slots_of(ids) {
            slot.leaving = true;
        }
    }

    /// The provider did not get these messages.
    pub fn come_back(&mut self, ids: &[&str]) {
        for slot in self.slots_of(ids) {
            slot.leaving = false;
        }
    }

    fn slots_of(&mut self, ids: &[&str]) -> impl Iterator<Item = &mut Slot<M>> {
        let slots = self.slots.iter_mut();
        slots.filter(|slot| ids.contains(&slot.mail.id()))
    }

    /// Takes a message back. `true` if the others wait for the user again, because they waited for
    /// that before this one came.
    pub fn withdraw(&mut self, id: &str) -> bool {
        self.remove(&[id]);
        self.slots.iter().all(|slot| slot.held) && self.hold()
    }

    /// The first message that moves the agent.
    pub fn first_move(&self) -> Option<&M> {
        let mut mail = self.slots.iter().map(|slot| &slot.mail);
        mail.find(|mail| mail.moves_agent())
    }

    /// Whether messages wait that go before any that moves the agent.
    pub fn waits_before_move(&self) -> bool {
        let mut before = self
            .slots
            .iter()
            .take_while(|slot| !slot.mail.moves_agent());
        before.any(|slot| !slot.leaving)
    }

    /// Forgets messages.
    pub fn remove(&mut self, ids: &[&str]) {
        self.slots.retain(|slot| !ids.contains(&slot.mail.id()));
        if self.slots.is_empty() {
            *self = Self::default();
        }
    }

    /// Forgets everything, and returns it.
    pub fn clear(&mut self) -> Vec<M> {
        let slots = std::mem::take(self).slots;
        slots.into_iter().map(|slot| slot.mail).collect()
    }

    fn queued(&self) -> impl Iterator<Item = &Slot<M>> {
        self.slots.iter().filter(|slot| !slot.leaving)
    }

    /// A message, and whether it is on its way to the provider.
    pub fn find(&self, id: &str) -> Option<(&M, bool)> {
        let slot = self.slots.iter().find(|slot| slot.mail.id() == id)?;
        Some((&slot.mail, slot.leaving))
    }

    /// Everything that is not at the provider yet.
    pub fn iter(&self) -> impl Iterator<Item = &M> {
        self.slots.iter().map(|slot| &slot.mail)
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Whether the messages wait for the next one of the user.
    pub fn is_held(&self) -> bool {
        self.phase == Phase::Held
    }
}

#[cfg(test)]
mod tests {
    use super::super::letters::{Event, From};
    use super::*;

    /// `a+plan` changes the agent to the mode `plan`, and `>a` moves it.
    struct Text(&'static str, Option<Sender>);

    impl Mail for Text {
        fn id(&self) -> &str {
            self.0
        }

        fn sender(&self) -> Option<&Sender> {
            self.1.as_ref()
        }

        fn is_command(&self) -> bool {
            self.0.starts_with('/')
        }

        fn mode(&self) -> Option<&str> {
            Some(self.0.split_once('+')?.1)
        }

        fn moves_agent(&self) -> bool {
            self.0.starts_with('>')
        }
    }

    const BUSY: Now = Now::Runs { takes_more: false };
    const OPEN: Now = Now::Runs { takes_more: true };

    fn user(id: &'static str) -> Text {
        Text(id, None)
    }

    fn agent(id: &'static str) -> Text {
        Text(id, Some(Sender::Agent(From::default())))
    }

    fn notice(id: &'static str) -> Text {
        Text(id, Some(Sender::Notice(From::default(), Event::Finished)))
    }

    /// What goes now. It is gone from the mailbox afterwards.
    fn goes(mailbox: &mut Mailbox<Text>, now: Now) -> Option<(Way, String)> {
        let release = mailbox.next(now).release?;
        let ids: Vec<_> = release.ids.iter().map(|id| &**id).collect();
        mailbox.remove(&ids);
        Some((release.way, ids.join(" ")))
    }

    #[test]
    fn messages_of_agents_wait_until_it_is_quiet() {
        let mut mailbox = Mailbox::default();
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        assert!(!mailbox.add(agent("a"), None, start, Now::Idle));
        assert_eq!(mailbox.opens_at(), Some(after(2)));
        assert!(!mailbox.add(notice("b"), Some(Haste::Join), after(1), Now::Idle));
        assert!(!mailbox.check_time(after(2), Now::Idle));
        assert_eq!(goes(&mut mailbox, Now::Idle), None);
        assert!(mailbox.check_time(after(3), Now::Idle));
        let both = Some((Way::Begin, "a b".into()));
        assert_eq!(goes(&mut mailbox, Now::Idle), both);
        assert!(mailbox.is_empty());

        // They do not wait forever if more and more come.
        for second in 0..10 {
            mailbox.add(agent("a"), None, after(second), Now::Idle);
        }
        assert_eq!(mailbox.opens_at(), Some(after(10)));
        // The user does not wait at all.
        assert!(mailbox.add(user("u"), None, after(9), Now::Idle));
        assert_eq!(mailbox.opens_at(), None);
    }

    #[test]
    fn an_agent_that_hurries_leaves_the_users_messages_in_the_queue() {
        let mut mailbox = Mailbox::default();
        let now = Instant::now();
        assert!(!mailbox.add(user("u"), None, now, OPEN));
        assert!(mailbox.add(agent("a"), Some(Haste::Join), now, OPEN));
        assert_eq!(goes(&mut mailbox, OPEN), Some((Way::Join, "a".into())));
        assert!(mailbox.add(agent("b"), Some(Haste::Replace), now, BUSY));
        assert_eq!(goes(&mut mailbox, BUSY), Some((Way::Replace, "b".into())));
        // Without a turn it does not get past them.
        mailbox.add(agent("c"), Some(Haste::Join), now, Now::Idle);
        let both = Some((Way::Begin, "u c".into()));
        assert_eq!(goes(&mut mailbox, Now::Idle), both);
    }

    #[test]
    fn an_agent_does_not_end_the_turn_of_a_provider_that_takes_nothing() {
        assert_eq!(Haste::Join.if_possible(BUSY), None);
        assert_eq!(Haste::Replace.if_possible(BUSY), Some(Haste::Replace));
        let mut mailbox = Mailbox::default();
        mailbox.add(agent("a"), Some(Haste::Join), Instant::now(), Now::Idle);
        let next = mailbox.next(BUSY);
        assert_eq!((next.release, &*next.calmed), (None, &["a".into()][..]));
        // The user can do that with the same message.
        assert_eq!(mailbox.hurry("a", Haste::Join), Some(vec!["a".into()]));
        let way = Way::JoinOrReplace;
        assert_eq!(goes(&mut mailbox, BUSY), Some((way, "a".into())));
        assert_eq!(mailbox.hurry("a", Haste::Join), None);
    }

    #[test]
    fn a_command_of_the_user_goes_alone() {
        let mut mailbox = Mailbox::default();
        let now = Instant::now();
        for mail in [user("a"), user("/b"), agent("/c"), user("d")] {
            mailbox.add(mail, None, now, BUSY);
        }
        let mut groups = vec![];
        while mailbox.turn_ended() {
            groups.extend(goes(&mut mailbox, Now::Idle).map(|(_, ids)| ids));
        }
        assert_eq!(groups, ["a", "/b", "/c d"]);
    }

    #[test]
    fn messages_before_a_change_of_the_mode_go_first() {
        let mut mailbox = Mailbox::default();
        for id in ["a", "b+x", "c", "d+x", "e+y", "f+x"] {
            mailbox.add(user(id), None, Instant::now(), BUSY);
        }
        let mut groups = vec![];
        while mailbox.turn_ended() {
            groups.extend(goes(&mut mailbox, Now::Idle).map(|(_, ids)| ids));
        }
        assert_eq!(groups, ["a", "b+x c d+x", "e+y", "f+x"]);
    }

    #[test]
    fn a_move_takes_no_other_message_along() {
        let now = Instant::now();
        let mut mailbox = Mailbox::default();
        for mail in [user("a"), user(">b"), user("c"), agent("d")] {
            mailbox.add(mail, None, now, BUSY);
        }
        // One that is asked for later still goes first, but after what waits already.
        mailbox.add_before_move(user(">e"), Some(Haste::Replace), now, BUSY);
        assert!(mailbox.waits_before_move());
        assert_eq!(goes(&mut mailbox, BUSY), Some((Way::Replace, "a".into())));
        assert!(!mailbox.waits_before_move());
        let mut groups = vec![];
        while mailbox.turn_ended() {
            groups.extend(goes(&mut mailbox, Now::Idle).map(|(_, ids)| ids));
        }
        assert_eq!(groups, [">e", ">b", "c d"]);
    }

    #[test]
    fn only_a_move_that_hurries_ends_the_turn() {
        let now = Instant::now();
        let mut mailbox = Mailbox::default();
        mailbox.add(user(">a"), None, now, OPEN);
        mailbox.add(agent("b"), Some(Haste::Replace), now, OPEN);
        assert_eq!(goes(&mut mailbox, OPEN), None);
        mailbox.hurry(">a", Haste::Join);
        assert_eq!(goes(&mut mailbox, OPEN), Some((Way::Replace, ">a".into())));
        assert_eq!(goes(&mut mailbox, OPEN), None);
        assert!(mailbox.turn_ended());
        let next = goes(&mut mailbox, Now::Idle);
        assert_eq!(next, Some((Way::Begin, "b".into())));
    }

    #[test]
    fn a_stop_holds_messages_until_the_next_one() {
        let mut mailbox = Mailbox::default();
        let now = Instant::now();
        assert!(!mailbox.hold());
        mailbox.add(agent("a"), Some(Haste::Replace), now, BUSY);
        assert!(mailbox.hold() && mailbox.is_held() && !mailbox.turn_ended());
        assert_eq!(goes(&mut mailbox, Now::Idle), None);

        // A message that is taken back lets nothing go.
        mailbox.add(user("u"), None, now, Now::Idle);
        assert!(!mailbox.is_held());
        assert!(mailbox.withdraw("u") && mailbox.is_held());

        assert!(mailbox.let_go() && !mailbox.let_go());
        assert!(mailbox.turn_ended());
        assert_eq!(
            goes(&mut mailbox, Now::Idle),
            Some((Way::Begin, "a".into()))
        );
    }

    #[test]
    fn a_message_that_is_on_its_way_is_not_sent_twice() {
        let mut mailbox = Mailbox::default();
        mailbox.restore([(user("a"), None, false), (user("b"), None, true)]);
        assert!(!mailbox.is_held() && mailbox.len() == 2);
        mailbox.leave(&["a"]);
        assert!(mailbox.find("a").is_some_and(|(_, leaving)| leaving));
        let next = mailbox.next(Now::Idle).release;
        assert_eq!(next.unwrap().ids, ["b"]);
        mailbox.come_back(&["a"]);
        let next = mailbox.next(Now::Idle).release;
        assert_eq!(next.unwrap().ids, ["a", "b"]);
        assert_eq!(mailbox.clear().len(), 2);
        assert!(mailbox.is_empty());
    }
}
