//! Listens to the keys that a person chooses for a shortcut.

use crate::key::{Keys, Press, written};
use crate::shortcuts::{Conflict, Shortcut, Shortcuts};
use crate::table::Id;
use crate::when::Platform;

/// The keys that were pressed so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorder {
    id: Id,
    combos: Vec<String>,
    held: Option<String>,
}

/// What can become of the keys that were pressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// They would only ever write something.
    Refused,
    /// They can be kept, also if others have them.
    Fits(Vec<Conflict>),
}

impl Recorder {
    pub const fn new(id: Id) -> Self {
        Self {
            id,
            combos: Vec::new(),
            held: None,
        }
    }

    pub const fn id(&self) -> Id {
        self.id
    }

    pub const fn is_empty(&self) -> bool {
        self.combos.is_empty()
    }

    /// A modifier went down. The others that are held are in there too.
    pub fn hold(&mut self, press: &Press) {
        self.held = Some(press.held()).filter(|held| !held.is_empty());
    }

    /// Another key follows the ones before it. Backspace alone takes the last one away.
    pub fn press(&mut self, press: &Press, shortcut: &Shortcut) {
        if press.place == "Backspace" && press.held().is_empty() {
            self.combos.pop();
            return;
        }
        match press.written() {
            Some(pressed) => {
                self.held = None;
                self.combos.push(shortcut.with_any_digit(&pressed));
            }
            None => self.hold(press),
        }
    }

    /// Each of the keys, and the modifiers that are held, as people read them.
    pub fn shown(&self, is_mac: bool) -> Vec<String> {
        let all = self.combos.iter().chain(&self.held);
        all.map(|combo| written(combo, is_mac)).collect()
    }

    /// A shortcut for the numbers has to end with one.
    pub fn can_end(&self, shortcut: &Shortcut) -> bool {
        let last = self.combos.last();
        last.is_some_and(|last| shortcut.can_end_with(last))
    }

    /// `None` before any key was pressed.
    pub fn keys(&self) -> Option<Keys> {
        Keys::read(&self.combos.join(" ")).ok()
    }

    pub fn verdict(&self, shortcuts: &Shortcuts, platform: Platform) -> Option<Verdict> {
        let conflicts = shortcuts.conflicts_with(self.id, &self.keys()?, platform);
        Some(conflicts.map_or(Verdict::Refused, Verdict::Fits))
    }

    /// The keys, if they can be kept as they are.
    pub fn finished(&self, shortcuts: &Shortcuts, platform: Platform) -> Option<Keys> {
        let fits = matches!(self.verdict(shortcuts, platform)?, Verdict::Fits(_));
        (fits && self.can_end(shortcuts.get(self.id)))
            .then(|| self.keys())
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Changes};

    const MAC: Platform = Platform {
        is_mac: true,
        is_desktop: true,
    };

    fn key(key: &str, place: &str) -> Press {
        Press {
            key: key.into(),
            place: place.into(),
            ..Press::default()
        }
    }

    fn ctrl(press: Press) -> Press {
        Press {
            ctrl: true,
            ..press
        }
    }

    fn first(shortcuts: &Shortcuts, action: Action) -> &Shortcut {
        let mut all = shortcuts.all().iter();
        let first = all.find(|own| own.action == action && own.is_on(MAC));
        first.expect("it has one")
    }

    #[test]
    fn keys_follow_each_other_and_backspace_takes_them_away() {
        let shortcuts = Shortcuts::new(Changes::default());
        let shortcut = first(&shortcuts, Action::ToggleSettings);
        let mut recorder = Recorder::new(shortcut.id);
        assert_eq!(recorder.verdict(&shortcuts, MAC), None);
        recorder.hold(&ctrl(key("Control", "ControlLeft")));
        assert_eq!(recorder.shown(true), ["⌃"]);
        recorder.press(&ctrl(key("k", "KeyK")), shortcut);
        recorder.press(&key("s", "KeyS"), shortcut);
        assert_eq!(recorder.shown(true), ["⌃K", "S"]);
        let keys = recorder.finished(&shortcuts, MAC).expect("they fit");
        assert_eq!(keys.as_str(), "Ctrl+K S");
        recorder.press(&key("Backspace", "Backspace"), shortcut);
        assert_eq!(recorder.shown(true), ["⌃K"]);
        recorder.press(&ctrl(key("Backspace", "Backspace")), shortcut);
        assert_eq!(recorder.shown(true), ["⌃K", "⌃⌫"]);
    }

    #[test]
    fn a_shortcut_for_numbers_ends_with_any_of_them() {
        let shortcuts = Shortcuts::new(Changes::default());
        let shortcut = first(&shortcuts, Action::JumpToTab);
        let mut recorder = Recorder::new(shortcut.id);
        recorder.press(&ctrl(key("k", "KeyK")), shortcut);
        assert!(!recorder.can_end(shortcut));
        assert_eq!(recorder.finished(&shortcuts, MAC), None);
        recorder.press(&ctrl(key("4", "Digit4")), shortcut);
        assert!(recorder.can_end(shortcut));
        let keys = recorder.keys().expect("they are keys");
        assert_eq!(keys.as_str(), "Ctrl+K Ctrl+Digit");
    }

    #[test]
    fn a_letter_alone_is_refused_where_people_write() {
        let shortcuts = Shortcuts::new(Changes::default());
        let shortcut = first(&shortcuts, Action::NextEffort);
        let mut recorder = Recorder::new(shortcut.id);
        recorder.press(&key("m", "KeyM"), shortcut);
        assert_eq!(recorder.verdict(&shortcuts, MAC), Some(Verdict::Refused));
        assert_eq!(recorder.finished(&shortcuts, MAC), None);
    }
}
