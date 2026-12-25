//! What the keys do in a text field, on a Mac and on other systems. As browsers do it there.

use gpui::{Keystroke, Modifiers};

use super::edited::{Direction, Step};
use crate::shortcut::Keyboard;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Goal {
    Beside(Step, Direction),
    /// To the edge of what is in one row on the screen.
    RowEdge(Direction),
    /// To the row above or below.
    Row(Direction),
    /// As far as one can see.
    Page(Direction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Act {
    Go(Goal),
    Extend(Goal),
    Delete(Goal),
    SelectAll,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    Return,
}

/// `None` for a key that writes something or that the field has no use for.
pub(super) fn act(key: &Keystroke, keyboard: Keyboard) -> Option<Act> {
    let held = key.modifiers;
    if held.function && keyboard == Keyboard::Other {
        return None;
    }
    let goal = match keyboard {
        Keyboard::Mac => mac_goal(&key.key, held),
        Keyboard::Other => other_goal(&key.key, held),
    };
    if let Some(goal) = goal {
        return Some(if held.shift {
            Act::Extend(goal)
        } else {
            Act::Go(goal)
        });
    }
    match keyboard {
        Keyboard::Mac => mac_act(&key.key, held),
        Keyboard::Other => other_act(&key.key, held),
    }
}

fn is(key: &str, back: &str, ahead: &str) -> Option<Direction> {
    if key == back {
        Some(Direction::Back)
    } else if key == ahead {
        Some(Direction::Ahead)
    } else {
        None
    }
}

fn mac_goal(key: &str, held: Modifiers) -> Option<Goal> {
    if held.control {
        // Its text fields know these keys from Emacs.
        let is_plain = !held.alt && !held.platform;
        return match key {
            _ if !is_plain => None,
            "a" => Some(Goal::Beside(Step::Line, Direction::Back)),
            "e" => Some(Goal::Beside(Step::Line, Direction::Ahead)),
            "b" => Some(Goal::Beside(Step::Letter, Direction::Back)),
            "f" => Some(Goal::Beside(Step::Letter, Direction::Ahead)),
            "p" => Some(Goal::Row(Direction::Back)),
            "n" => Some(Goal::Row(Direction::Ahead)),
            _ => None,
        };
    }
    if let Some(direction) = is(key, "left", "right") {
        return match (held.platform, held.alt) {
            (true, false) => Some(Goal::RowEdge(direction)),
            (false, true) => Some(Goal::Beside(Step::Word, direction)),
            (false, false) => Some(Goal::Beside(Step::Letter, direction)),
            (true, true) => None,
        };
    }
    if let Some(direction) = is(key, "up", "down") {
        return match (held.platform, held.alt) {
            (true, false) => Some(Goal::Beside(Step::All, direction)),
            (false, true) => Some(Goal::Beside(Step::Paragraph, direction)),
            (false, false) => Some(Goal::Row(direction)),
            (true, true) => None,
        };
    }
    if held.platform || held.alt {
        return None;
    }
    let page = is(key, "pageup", "pagedown").map(Goal::Page);
    // Home and End only select there, and otherwise scroll.
    let end = is(key, "home", "end").filter(|_| held.shift);
    page.or(end.map(|direction| Goal::Beside(Step::All, direction)))
}

fn other_goal(key: &str, held: Modifiers) -> Option<Goal> {
    if held.alt || held.platform {
        return None;
    }
    if let Some(direction) = is(key, "left", "right") {
        let step = if held.control {
            Step::Word
        } else {
            Step::Letter
        };
        return Some(Goal::Beside(step, direction));
    }
    if let Some(direction) = is(key, "up", "down") {
        return Some(if held.control {
            Goal::Beside(Step::Paragraph, direction)
        } else {
            Goal::Row(direction)
        });
    }
    if let Some(direction) = is(key, "home", "end") {
        return Some(if held.control {
            Goal::Beside(Step::All, direction)
        } else {
            Goal::RowEdge(direction)
        });
    }
    let page = is(key, "pageup", "pagedown").filter(|_| !held.control);
    page.map(Goal::Page)
}

/// Which keys are held, besides Shift.
fn only(held: Modifiers) -> (bool, bool, bool) {
    (held.control, held.alt, held.platform)
}

const NOTHING: (bool, bool, bool) = (false, false, false);
const CONTROL: (bool, bool, bool) = (true, false, false);
const ALT: (bool, bool, bool) = (false, true, false);
const COMMAND: (bool, bool, bool) = (false, false, true);

fn mac_act(key: &str, held: Modifiers) -> Option<Act> {
    let direction = is(key, "backspace", "delete");
    let goal = match (only(held), key) {
        (NOTHING, _) => direction.map(|to| Goal::Beside(Step::Letter, to)),
        (ALT, _) => direction.map(|to| Goal::Beside(Step::Word, to)),
        (COMMAND, _) => direction.map(Goal::RowEdge),
        (CONTROL, "h") => Some(Goal::Beside(Step::Letter, Direction::Back)),
        (CONTROL, "d") => Some(Goal::Beside(Step::Letter, Direction::Ahead)),
        (CONTROL, "k") => Some(Goal::Beside(Step::Line, Direction::Ahead)),
        _ => None,
    };
    if let Some(goal) = goal {
        return Some(Act::Delete(goal));
    }
    match only(held) {
        NOTHING | ALT if key == "enter" => Some(Act::Return),
        COMMAND => letter_act(key, held.shift),
        _ => None,
    }
}

fn other_act(key: &str, held: Modifiers) -> Option<Act> {
    match (only(held), held.shift, key) {
        (NOTHING, false, "backspace") | (NOTHING, true, "backspace") => {
            Some(Act::Delete(Goal::Beside(Step::Letter, Direction::Back)))
        }
        (NOTHING, false, "delete") => {
            Some(Act::Delete(Goal::Beside(Step::Letter, Direction::Ahead)))
        }
        (CONTROL, false, "backspace") => {
            Some(Act::Delete(Goal::Beside(Step::Word, Direction::Back)))
        }
        (CONTROL, false, "delete") => Some(Act::Delete(Goal::Beside(Step::Word, Direction::Ahead))),
        (NOTHING, true, "delete") => Some(Act::Cut),
        (NOTHING, true, "insert") => Some(Act::Paste),
        (CONTROL, false, "insert") => Some(Act::Copy),
        (CONTROL, false, "y") => Some(Act::Redo),
        (NOTHING, _, "enter") => Some(Act::Return),
        (CONTROL, shift, _) => letter_act(key, shift),
        _ => None,
    }
}

/// With Command on a Mac and with Control elsewhere.
fn letter_act(key: &str, shift: bool) -> Option<Act> {
    match (key, shift) {
        ("a", false) => Some(Act::SelectAll),
        ("c", false) => Some(Act::Copy),
        ("x", false) => Some(Act::Cut),
        ("v", _) => Some(Act::Paste),
        ("z", false) => Some(Act::Undo),
        ("z", true) => Some(Act::Redo),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(keyboard: Keyboard, keys: &'static str) -> Option<Act> {
        // "cmd" means Command only here, not the main key of each system.
        act(&Keystroke::parse(keys).expect("keys"), keyboard)
    }

    #[test]
    fn a_mac_has_other_keys_than_the_rest() {
        use Direction::{Ahead, Back};
        for (keys, mac, other) in [
            (
                "left",
                Some(Act::Go(Goal::Beside(Step::Letter, Back))),
                Some(Act::Go(Goal::Beside(Step::Letter, Back))),
            ),
            ("cmd-left", Some(Act::Go(Goal::RowEdge(Back))), None),
            (
                "alt-shift-right",
                Some(Act::Extend(Goal::Beside(Step::Word, Ahead))),
                None,
            ),
            (
                "ctrl-right",
                None,
                Some(Act::Go(Goal::Beside(Step::Word, Ahead))),
            ),
            ("home", None, Some(Act::Go(Goal::RowEdge(Back)))),
            (
                "ctrl-a",
                Some(Act::Go(Goal::Beside(Step::Line, Back))),
                Some(Act::SelectAll),
            ),
            ("cmd-a", Some(Act::SelectAll), None),
            (
                "ctrl-k",
                Some(Act::Delete(Goal::Beside(Step::Line, Ahead))),
                None,
            ),
            ("cmd-shift-z", Some(Act::Redo), None),
            ("ctrl-y", None, Some(Act::Redo)),
            ("shift-insert", None, Some(Act::Paste)),
            ("enter", Some(Act::Return), Some(Act::Return)),
            ("shift-enter", Some(Act::Return), Some(Act::Return)),
            ("cmd-enter", None, None),
            ("a", None, None),
            ("tab", None, None),
            ("escape", None, None),
        ] {
            assert_eq!(on(Keyboard::Mac, keys), mac, "{keys} on a Mac");
            assert_eq!(on(Keyboard::Other, keys), other, "{keys} elsewhere");
        }
    }
}
