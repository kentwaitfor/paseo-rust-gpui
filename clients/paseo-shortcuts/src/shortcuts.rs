//! Which shortcut a key runs.

use std::cmp::Reverse;
use std::time::Duration;

use crate::action::Action;
use crate::changes::{Change, Changes};
use crate::key::{Combo, Digit, Keys, Meeting, Modifier, Press};
use crate::table::{Entry, Id, TABLE};
use crate::when::{Platform, Situation, When};

/// How long the next key of several can take.
const PATIENCE: Duration = Duration::from_millis(1500);

/// What the app can do at the moment.
pub trait Actions {
    /// Whether there is somebody who may do it.
    fn can_run(&self, action: Action) -> bool;

    /// Does it, unless it has nothing to do. Then the key goes on to the next shortcut.
    fn run(&mut self, action: Action, digit: Option<Digit>) -> bool;
}

/// A shortcut as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub id: Id,
    pub action: Action,
    /// `None` after the person took them away.
    pub keys: Option<Keys>,
    pub is_changed: bool,
    /// What has the focus gets the key as well.
    pub passes: bool,
    /// The action goes on until the modifier comes up.
    pub is_held: bool,
    is_once: bool,
    has_digit: bool,
    pub(crate) when: When,
}

/// In a text, a letter is only a letter.
fn guarded(when: When, keys: &Keys) -> When {
    match keys.combos()[0].writes() {
        true => when.beside_text().beside_terminal().beside_command_center(),
        false => when,
    }
}

/// Where the shortcut works with other keys than its own.
fn changed(when: When, keys: &Keys) -> When {
    // It was only about what its own keys do in a text.
    guarded(when.also_in_text(), keys)
}

impl Shortcut {
    fn new(entry: &Entry, changes: &Changes) -> Self {
        let own = Keys::read(entry.keys).expect("the table has only keys that exist");
        let has_digit = own.has_any_digit();
        let (keys, when, is_changed) = match changes.of(entry.id) {
            Change::Away => (None, entry.when, true),
            Change::Keys(keys) if let Ok(keys) = Keys::read(keys) => {
                let when = changed(entry.when, &keys);
                (Some(keys), when, true)
            }
            Change::Keys(_) | Change::None => {
                let when = guarded(entry.when, &own);
                (Some(own), when, false)
            }
        };
        Self {
            id: entry.id,
            action: entry.action,
            keys,
            is_changed,
            passes: entry.passes,
            is_held: entry.is_held,
            is_once: entry.is_once,
            has_digit,
            when,
        }
    }

    fn combos(&self) -> &[Combo] {
        self.keys.as_ref().map_or(&[], Keys::combos)
    }

    pub fn is_on(&self, platform: Platform) -> bool {
        self.when.is_on(platform)
    }

    /// Whether the key is the one at this step.
    fn is_pressed(&self, step: usize, press: &Press, is_mac: bool) -> bool {
        let combos = self.combos();
        let is_last = step + 1 == combos.len();
        let combo = combos.get(step);
        combo.is_some_and(|combo| combo.is_pressed(press, is_mac))
            && !(press.repeats && self.is_once && is_last)
    }

    /// Whether it works for keys that a web page has no use for. `writes` tells whether one writes in the page.
    fn works_from_page(&self, writes: bool, is_mac: bool) -> bool {
        !(writes && self.when.is_beside_text())
            && self.combos().iter().all(|combo| combo.leaves_page(is_mac))
    }

    fn meets(&self, other: &Self, platform: Platform) -> Option<Meeting> {
        let is_possible = self.id != other.id
            && self.is_on(platform)
            && other.is_on(platform)
            && self.when.meets(&other.when);
        let (own, others) = (self.keys.as_ref()?, other.keys.as_ref()?);
        is_possible
            .then(|| own.meets(others, platform.is_mac))
            .flatten()
    }

    /// The keys that the person pressed for it, as they are kept. All numbers go on together.
    pub fn with_any_digit(&self, pressed: &str) -> String {
        let is_digit = |digit: &str| matches!(digit.as_bytes(), [b'1'..=b'9']);
        match pressed.rsplit_once('+') {
            _ if !self.has_digit => pressed.to_owned(),
            Some((before, digit)) if is_digit(digit) => format!("{before}+Digit"),
            None if is_digit(pressed) => "Digit".to_owned(),
            _ => pressed.to_owned(),
        }
    }

    /// Whether the last keys that the person pressed can be the end.
    pub fn can_end_with(&self, pressed: &str) -> bool {
        let last = pressed.rsplit('+').next().unwrap_or_default();
        let is_digit = last == "Digit" || matches!(last.as_bytes(), [b'1'..=b'9']);
        !pressed.is_empty() && (!self.has_digit || is_digit)
    }
}

/// Two shortcuts that one key could run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conflict {
    pub one: Id,
    pub other: Id,
    pub kind: Meeting,
}

/// What happened to a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// It is nobody's. It goes to what has the focus.
    Passed,
    /// It may be the first of several.
    Waiting,
    Ran(Id),
}

/// What a key does if whoever may do it does not decline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub id: Id,
    pub action: Action,
    pub digit: Option<Digit>,
    /// What has the focus gets the key as well.
    pub passes: bool,
    /// Not again while the key is held.
    pub is_once: bool,
}

/// What a key can do.
#[derive(Debug)]
pub struct Found {
    /// The first of these that is not declined.
    pub runs: Vec<Run>,
    /// If all of them are.
    begun: Option<Begun>,
}

/// The keys pressed so far may be how these begin.
#[derive(Debug)]
struct Begun {
    step: usize,
    ids: Vec<Id>,
    ends: Duration,
}

/// All shortcuts, with what the person changed.
#[derive(Debug)]
pub struct Shortcuts {
    all: Vec<Shortcut>,
    changes: Changes,
    begun: Option<Begun>,
}

impl Shortcuts {
    pub fn new(changes: Changes) -> Self {
        let all = TABLE.iter().map(|entry| Shortcut::new(entry, &changes));
        Self {
            all: all.collect(),
            changes,
            begun: None,
        }
    }

    pub const fn changes(&self) -> &Changes {
        &self.changes
    }

    pub fn change(&mut self, changes: Changes) {
        let before = std::mem::replace(self, Self::new(changes));
        let Some(mut begun) = before.begun else {
            return;
        };
        // What was pressed so far has to mean the same still.
        let first = |shortcuts: &[Shortcut], id| {
            let shortcut = shortcuts.iter().find(|shortcut| shortcut.id == id);
            let combos = shortcut.map(Shortcut::combos)?;
            let is_longer = combos.len() > begun.step;
            is_longer.then(|| combos[..begun.step].to_vec())
        };
        let is_same = |id: &Id| first(&self.all, *id) == first(&before.all, *id);
        let stays = |id: &Id| first(&self.all, *id).is_some() && is_same(id);
        let ids = begun.ids.iter().copied().filter(stays);
        begun.ids = ids.collect();
        self.begun = (!begun.ids.is_empty()).then_some(begun);
    }

    /// In the order in which they count.
    pub fn all(&self) -> &[Shortcut] {
        &self.all
    }

    pub fn get(&self, id: Id) -> &Shortcut {
        let shortcut = self.all.iter().find(|shortcut| shortcut.id == id);
        shortcut.expect("each id is in the table")
    }

    fn of(&self, action: Action, platform: Platform) -> impl Iterator<Item = &Shortcut> {
        let all = self.all.iter();
        all.filter(move |shortcut| shortcut.action == action && shortcut.is_on(platform))
    }

    /// What is written beside the action.
    pub fn keys_of(&self, action: Action, platform: Platform) -> Option<&Keys> {
        let mut shortcuts = self.of(action, platform);
        shortcuts.find_map(|shortcut| shortcut.keys.as_ref())
    }

    /// The keys that count for what goes on while a modifier is held.
    fn first_keys(&self, action: Action, platform: Platform) -> Option<&Keys> {
        self.of(action, platform).next()?.keys.as_ref()
    }

    /// The modifier that shows the numbers of the workspaces while it is held.
    pub fn held_for_numbers(&self, platform: Platform) -> Option<Modifier> {
        self.first_keys(Action::JumpToWorkspace, platform)?
            .held_for_numbers(platform.is_mac)
    }

    /// The modifier that ends an action that goes on. Without one, only another key does.
    pub fn held_until(&self, action: Action, platform: Platform) -> Option<Modifier> {
        self.first_keys(action, platform)?
            .held_until(platform.is_mac)
    }

    /// The key of an action without its modifiers, such as `Tab`.
    pub fn only_key(&self, action: Action, platform: Platform) -> Option<String> {
        self.first_keys(action, platform)?.only_key()
    }

    /// Forgets the first of several keys.
    pub fn start_over(&mut self) {
        self.begun = None;
    }

    /// Finds what a key can do, and tells nobody. Modifiers on their own are no keys here. After
    /// this, [`Self::start_over`] is due, and [`Self::wait_for`] if nobody runs any of it.
    pub fn find(
        &self,
        press: &Press,
        now: &Situation,
        time: Duration,
        can_run: impl Fn(Action) -> bool,
    ) -> Found {
        self.find_among(|_| true, press, now, time, can_run)
    }

    /// The same for a key that a web page got first and has no use for.
    pub fn find_from_page(
        &self,
        press: &Press,
        writes: bool,
        now: &Situation,
        time: Duration,
        can_run: impl Fn(Action) -> bool,
    ) -> Found {
        let is_mac = now.platform.is_mac;
        let works = |shortcut: &Shortcut| shortcut.works_from_page(writes, is_mac);
        self.find_among(works, press, now, time, can_run)
    }

    fn find_among(
        &self,
        counts: impl Fn(&Shortcut) -> bool,
        press: &Press,
        now: &Situation,
        time: Duration,
        can_run: impl Fn(Action) -> bool,
    ) -> Found {
        let begun = self.begun.as_ref().filter(|begun| time < begun.ends);
        let step = begun.map_or(0, |begun| begun.step);
        let is_mac = now.platform.is_mac;
        let mut pressed = Vec::new();
        for shortcut in &self.all {
            let is_begun = |begun: &Begun| begun.ids.contains(&shortcut.id);
            let is_next = begun.is_none_or(is_begun)
                && shortcut.is_pressed(step, press, is_mac)
                && shortcut.when.holds(now)
                && counts(shortcut);
            if !is_next {
                continue;
            }
            let is_last = step + 1 == shortcut.combos().len();
            if is_last || step > 0 || can_run(shortcut.action) {
                pressed.push((shortcut, is_last));
            }
        }
        // The person's own keys go first.
        pressed.sort_by_key(|(shortcut, _)| Reverse(shortcut.is_changed));
        let ends = pressed.iter().take_while(|(_, is_last)| *is_last);
        let runs = ends.map(|(shortcut, _)| Run {
            id: shortcut.id,
            action: shortcut.action,
            digit: press.digit().filter(|_| shortcut.has_digit),
            passes: shortcut.passes,
            is_once: shortcut.is_once,
        });
        let longer = pressed.iter().filter(|(_, is_last)| !is_last);
        let ids: Vec<_> = longer.map(|(shortcut, _)| shortcut.id).collect();
        Found {
            runs: runs.collect(),
            begun: (!ids.is_empty()).then(|| Begun {
                step: step + 1,
                ids,
                ends: time + PATIENCE,
            }),
        }
    }

    /// Goes on with those that `found` may be the beginning of. False if there are none.
    pub fn wait_for(&mut self, found: Found) -> bool {
        self.begun = found.begun;
        self.begun.is_some()
    }

    /// Finds what a key does, and does it.
    pub fn press(
        &mut self,
        press: &Press,
        now: &Situation,
        time: Duration,
        actions: &mut impl Actions,
    ) -> Outcome {
        let found = self.find(press, now, time, |action| actions.can_run(action));
        self.start_over();
        for run in &found.runs {
            if actions.run(run.action, run.digit) {
                return Outcome::Ran(run.id);
            }
        }
        match self.wait_for(found) {
            true => Outcome::Waiting,
            false => Outcome::Passed,
        }
    }

    /// Those that are in each other's way.
    pub fn conflicts(&self, platform: Platform) -> Vec<Conflict> {
        let after = |at: usize| self.all[at + 1..].iter();
        let all = self.all.iter().enumerate();
        all.flat_map(|(at, one)| after(at).filter_map(move |other| conflict(one, other, platform)))
            .collect()
    }

    /// What else the keys of a shortcut do, by what people read. Another shortcut for the same action is in
    /// nobody's way.
    pub fn others(&self, id: Id, conflicts: &[Conflict]) -> Vec<&'static str> {
        let own = self.get(id).action;
        let mut others = Vec::new();
        for conflict in conflicts {
            let other = match (conflict.one == id, conflict.other == id) {
                (true, _) => conflict.other,
                (_, true) => conflict.one,
                _ => continue,
            };
            let action = self.get(other).action;
            if action != own && !others.contains(&action.label()) {
                others.push(action.label());
            }
        }
        others
    }

    /// What would be in the way if the person chose these keys. `None` if they would never do anything.
    pub fn conflicts_with(&self, id: Id, keys: &Keys, platform: Platform) -> Option<Vec<Conflict>> {
        let mut shortcut = self.get(id).clone();
        let entry = TABLE.iter().find(|entry| entry.id == id)?;
        shortcut.when = changed(entry.when, keys);
        shortcut.keys = Some(keys.clone());
        if !shortcut.is_on(platform) || !shortcut.when.can_hold() {
            return None;
        }
        let others = self.all.iter();
        Some(
            others
                .filter_map(|other| conflict(&shortcut, other, platform))
                .collect(),
        )
    }
}

fn conflict(one: &Shortcut, other: &Shortcut, platform: Platform) -> Option<Conflict> {
    Some(Conflict {
        one: one.id,
        other: other.id,
        kind: one.meets(other, platform)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::when::Focus;

    fn from_page(key: &str, place: &str, is_mac: bool, writes: bool) -> Vec<Action> {
        let press = Press {
            key: key.into(),
            place: place.into(),
            ctrl: !is_mac,
            meta: is_mac,
            ..Press::default()
        };
        let now = Situation {
            platform: Platform {
                is_mac,
                is_desktop: true,
            },
            focus: Focus::Browser,
            has_command_center: false,
        };
        let shortcuts = Shortcuts::new(Changes::default());
        let found = shortcuts.find_from_page(&press, writes, &now, Duration::ZERO, |_| true);
        found.runs.iter().map(|run| run.action).collect()
    }

    #[test]
    fn browsers_on_a_mac_keep_the_keys_for_back_and_forward() {
        assert_eq!(from_page("[", "BracketLeft", true, false), []);
        let elsewhere = from_page("[", "BracketLeft", false, false);
        assert_eq!(elsewhere, [Action::PreviousWorkspace]);
    }

    #[test]
    fn some_keys_do_not_count_where_one_writes() {
        for shortcut in &Shortcuts::new(Changes::default()).all {
            let is_beside = shortcut.when.is_beside_text();
            let leaves = shortcut.works_from_page(false, false);
            assert_eq!(shortcut.works_from_page(true, false), leaves && !is_beside);
        }
        assert_eq!(from_page("b", "KeyB", false, true), [Action::ToggleSidebar]);
    }
}
