//! What the keys do in an editor, on a Mac and on other systems: those of CodeMirror.

use gpui::{Keystroke, Modifiers};
use paseo_content::source::commands::Direction;

use crate::shortcut::Keyboard;

use Direction::{Ahead, Back};

/// Where the caret goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Goal {
    Letter(Direction),
    Word(Direction),
    /// Over the next part of the code, or out of the one around the caret.
    Part(Direction),
    /// The start or the end of what is in one row on the screen.
    RowEdge(Direction),
    LineEdge(Direction),
    Row(Direction),
    /// As far as one can see.
    Page(Direction),
    All(Direction),
}

impl Goal {
    pub const fn direction(self) -> Direction {
        match self {
            Self::Letter(to)
            | Self::Word(to)
            | Self::Part(to)
            | Self::RowEdge(to)
            | Self::LineEdge(to)
            | Self::Row(to)
            | Self::Page(to)
            | Self::All(to) => to,
        }
    }
}

/// Up to where something is deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Erased {
    Letter(Direction),
    Word(Direction),
    RowEdge(Direction),
    /// The end of the line, or its break.
    RestOfLine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    Go(Goal),
    Extend(Goal),
    /// To the other side of the bracket beside the caret.
    CrossBrackets,
    /// To the nearest row of another line.
    GoToOtherLine(Direction),
    Delete(Erased),
    BreakLine,
    AddLine,
    SplitLine,
    SwapLetters,
    Indent(Direction),
    /// Indents the selected lines as the language wants it.
    IndentAnew,
    MoveLines(Direction),
    CopyLines(Direction),
    DeleteLines,
    /// Makes comments of the selected lines, or code of them.
    CommentLines,
    /// Does so with just what is selected.
    CommentBlock,
    SelectLine,
    /// Selects the part of the code around what is selected.
    SelectAround,
    /// Selects the word at the caret, or shows where the selected text is next.
    SelectWord,
    SelectAll,
    /// Selects nothing any more.
    Collapse,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    /// Selects what was selected before, or takes back the change that was after that.
    UndoSelection,
    RedoSelection,
    Save,
    /// Goes to the next match, or to the one before.
    Find(Direction),
    /// Asks for a line to go to.
    GoToLine,
    /// From now on Tab leaves the editor, or indents again.
    SwitchTab,
}

/// `None` for a key that writes something or that the editor has no use for.
pub(super) fn command(key: &Keystroke, keyboard: Keyboard) -> Option<Command> {
    let held = key.modifiers;
    if held.function && keyboard == Keyboard::Other {
        return None;
    }
    let (name, held) = (&*key.key, Held::of(held, keyboard));
    if let Some(goal) = goal(name, held, keyboard) {
        return Some(if key.modifiers.shift {
            Command::Extend(goal)
        } else {
            Command::Go(goal)
        });
    }
    if let Some(command) = anywhere(name, held, key.modifiers.shift) {
        return Some(command);
    }
    match keyboard {
        Keyboard::Mac => mac(name, held, key.modifiers.shift),
        Keyboard::Other => other(name, held, key.modifiers.shift),
    }
}

/// Which keys are held, besides Shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Nothing,
    /// Command on a Mac, and Control elsewhere.
    Main,
    Alt,
    MainAlt,
    /// Only on a Mac.
    Control,
    ControlAlt,
    Others,
}

impl Held {
    fn of(held: Modifiers, keyboard: Keyboard) -> Self {
        let (main, control) = match keyboard {
            Keyboard::Mac => (held.platform, held.control),
            Keyboard::Other if held.platform => return Self::Others,
            Keyboard::Other => (held.control, false),
        };
        match (main, control, held.alt) {
            (false, false, false) => Self::Nothing,
            (true, false, false) => Self::Main,
            (false, false, true) => Self::Alt,
            (true, false, true) => Self::MainAlt,
            (false, true, false) => Self::Control,
            (false, true, true) => Self::ControlAlt,
            (true, true, _) => Self::Others,
        }
    }
}

fn is(key: &str, back: &str, ahead: &str) -> Option<Direction> {
    if key == back {
        Some(Back)
    } else if key == ahead {
        Some(Ahead)
    } else {
        None
    }
}

fn goal(key: &str, held: Held, keyboard: Keyboard) -> Option<Goal> {
    let is_mac = keyboard == Keyboard::Mac;
    let word = if is_mac { Held::Alt } else { Held::Main };
    let sideways = is(key, "left", "right");
    let vertical = is(key, "up", "down");
    match held {
        Held::Nothing => {
            let page = is(key, "pageup", "pagedown").map(Goal::Page);
            let edge = is(key, "home", "end").map(Goal::RowEdge);
            let letter = sideways.map(Goal::Letter);
            letter.or(vertical.map(Goal::Row)).or(page).or(edge)
        }
        _ if held == word && sideways.is_some() => sideways.map(Goal::Word),
        Held::Main => {
            let all = is(key, "home", "end").or(vertical.filter(|_| is_mac));
            let edge = sideways.filter(|_| is_mac).map(Goal::RowEdge);
            all.map(Goal::All).or(edge)
        }
        Held::Control => match key {
            "b" => Some(Goal::Letter(Back)),
            "f" => Some(Goal::Letter(Ahead)),
            "p" => Some(Goal::Row(Back)),
            "n" => Some(Goal::Row(Ahead)),
            "a" => Some(Goal::LineEdge(Back)),
            "e" => Some(Goal::LineEdge(Ahead)),
            _ => vertical.map(Goal::Page).or(sideways.map(Goal::Part)),
        },
        Held::Alt if !is_mac => sideways.map(Goal::Part),
        _ => None,
    }
}

/// The same with the main key of each system.
fn anywhere(key: &str, held: Held, shift: bool) -> Option<Command> {
    Some(match (held, key, shift) {
        (Held::Nothing, "enter", _) => Command::BreakLine,
        (Held::Nothing, "backspace", _) => Command::Delete(Erased::Letter(Back)),
        (Held::Nothing, "delete", false) => Command::Delete(Erased::Letter(Ahead)),
        (Held::Nothing, "escape", false) => Command::Collapse,
        (Held::Alt, "up", false) => Command::MoveLines(Back),
        (Held::Alt, "down", false) => Command::MoveLines(Ahead),
        (Held::Alt, "up", true) => Command::CopyLines(Back),
        (Held::Alt, "down", true) => Command::CopyLines(Ahead),
        (Held::Main, "enter", false) => Command::AddLine,
        (Held::MainAlt, "up", false) => Command::GoToOtherLine(Back),
        (Held::MainAlt, "down", false) => Command::GoToOtherLine(Ahead),
        // Some systems tell which sign it is with Shift.
        (Held::Main, "\\", true) | (Held::Main, "|", _) => Command::CrossBrackets,
        (Held::MainAlt, "\\", false) => Command::IndentAnew,
        (Held::Main, "i", false) => Command::SelectAround,
        (Held::Main, "d", false) => Command::SelectWord,
        (Held::Main, "[", false) => Command::Indent(Back),
        (Held::Main, "]", false) => Command::Indent(Ahead),
        (Held::Main, "k", true) => Command::DeleteLines,
        (Held::Main, "/", false) => Command::CommentLines,
        (Held::Alt, "a", true) => Command::CommentBlock,
        (Held::Main, "a", false) => Command::SelectAll,
        (Held::Main, "s", false) => Command::Save,
        (Held::Nothing, "f3", false) | (Held::Main, "g", false) => Command::Find(Ahead),
        (Held::Nothing, "f3", true) | (Held::Main, "g", true) => Command::Find(Back),
        (Held::MainAlt, "g", false) => Command::GoToLine,
        (Held::Main, "c", false) => Command::Copy,
        (Held::Main, "x", false) => Command::Cut,
        (Held::Main, "v", _) => Command::Paste,
        (Held::Main, "z", false) => Command::Undo,
        (Held::Main, "z", true) => Command::Redo,
        (Held::Main, "u", false) => Command::UndoSelection,
        _ => return None,
    })
}

fn mac(key: &str, held: Held, shift: bool) -> Option<Command> {
    if (held, key, shift) == (Held::Alt, "m", true) {
        return Some(Command::SwitchTab);
    }
    if (held, key, shift) == (Held::Main, "u", true) {
        return Some(Command::RedoSelection);
    }
    if shift {
        return None;
    }
    let erased = is(key, "backspace", "delete");
    let erased = match (held, key) {
        (Held::Alt, _) => erased.map(Erased::Word),
        (Held::Main, _) => erased.map(Erased::RowEdge),
        (Held::Control, "d") => Some(Erased::Letter(Ahead)),
        (Held::Control, "h") => Some(Erased::Letter(Back)),
        (Held::Control, "k") => Some(Erased::RestOfLine),
        (Held::ControlAlt, "h") => Some(Erased::Word(Back)),
        _ => None,
    };
    if let Some(erased) = erased {
        return Some(Command::Delete(erased));
    }
    match (held, key) {
        (Held::Control, "o") => Some(Command::SplitLine),
        (Held::Control, "t") => Some(Command::SwapLetters),
        (Held::Control, "v") => Some(Command::Go(Goal::Page(Ahead))),
        (Held::Control, "l") => Some(Command::SelectLine),
        _ => None,
    }
}

fn other(key: &str, held: Held, shift: bool) -> Option<Command> {
    Some(match (held, key, shift) {
        (Held::Main, "backspace", false) => Command::Delete(Erased::Word(Back)),
        (Held::Main, "delete", false) => Command::Delete(Erased::Word(Ahead)),
        (Held::Main, "y", false) => Command::Redo,
        (Held::Alt, "l", false) => Command::SelectLine,
        (Held::Main, "m", false) => Command::SwitchTab,
        (Held::Alt, "u", false) => Command::RedoSelection,
        // The browser does these.
        (Held::Nothing, "delete", true) => Command::Cut,
        (Held::Nothing, "insert", true) => Command::Paste,
        (Held::Main, "insert", false) => Command::Copy,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mac_has_other_keys_than_the_rest() {
        let go = |goal| Some(Command::Go(goal));
        for (keys, mac, other) in [
            ("left", go(Goal::Letter(Back)), go(Goal::Letter(Back))),
            ("alt-left", go(Goal::Word(Back)), go(Goal::Part(Back))),
            ("ctrl-left", go(Goal::Part(Back)), go(Goal::Word(Back))),
            (
                "alt-shift-right",
                Some(Command::Extend(Goal::Word(Ahead))),
                Some(Command::Extend(Goal::Part(Ahead))),
            ),
            ("cmd-alt-up", Some(Command::GoToOtherLine(Back)), None),
            ("ctrl-alt-down", None, Some(Command::GoToOtherLine(Ahead))),
            ("cmd-shift-\\", Some(Command::CrossBrackets), None),
            ("ctrl-shift-\\", None, Some(Command::CrossBrackets)),
            ("ctrl-|", None, Some(Command::CrossBrackets)),
            ("ctrl-\\", None, None),
            ("ctrl-alt-\\", None, Some(Command::IndentAnew)),
            ("cmd-i", Some(Command::SelectAround), None),
            ("ctrl-i", None, Some(Command::SelectAround)),
            (
                "ctrl-d",
                Some(Command::Delete(Erased::Letter(Ahead))),
                Some(Command::SelectWord),
            ),
            ("cmd-d", Some(Command::SelectWord), None),
            ("alt-shift-m", Some(Command::SwitchTab), None),
            ("ctrl-m", None, Some(Command::SwitchTab)),
            ("cmd-left", go(Goal::RowEdge(Back)), None),
            ("home", go(Goal::RowEdge(Back)), go(Goal::RowEdge(Back))),
            ("ctrl-home", None, go(Goal::All(Back))),
            ("cmd-up", go(Goal::All(Back)), None),
            ("ctrl-up", go(Goal::Page(Back)), None),
            (
                "shift-pagedown",
                Some(Command::Extend(Goal::Page(Ahead))),
                Some(Command::Extend(Goal::Page(Ahead))),
            ),
            (
                "alt-shift-down",
                Some(Command::CopyLines(Ahead)),
                Some(Command::CopyLines(Ahead)),
            ),
            ("ctrl-a", go(Goal::LineEdge(Back)), Some(Command::SelectAll)),
            ("ctrl-k", Some(Command::Delete(Erased::RestOfLine)), None),
            ("ctrl-shift-k", None, Some(Command::DeleteLines)),
            ("cmd-/", Some(Command::CommentLines), None),
            ("ctrl-/", None, Some(Command::CommentLines)),
            (
                "alt-shift-a",
                Some(Command::CommentBlock),
                Some(Command::CommentBlock),
            ),
            ("cmd-shift-z", Some(Command::Redo), None),
            ("cmd-s", Some(Command::Save), None),
            ("ctrl-s", None, Some(Command::Save)),
            ("ctrl-y", None, Some(Command::Redo)),
            ("cmd-u", Some(Command::UndoSelection), None),
            ("ctrl-u", None, Some(Command::UndoSelection)),
            ("cmd-shift-u", Some(Command::RedoSelection), None),
            ("alt-u", None, Some(Command::RedoSelection)),
            // The window's own action for it is asked instead.
            ("tab", None, None),
            (
                "shift-f3",
                Some(Command::Find(Back)),
                Some(Command::Find(Back)),
            ),
            ("cmd-g", Some(Command::Find(Ahead)), None),
            ("cmd-alt-g", Some(Command::GoToLine), None),
            ("ctrl-alt-g", None, Some(Command::GoToLine)),
            ("a", None, None),
            ("shift-a", None, None),
            ("f5", None, None),
        ] {
            let on = |keyboard| command(&Keystroke::parse(keys).expect("keys"), keyboard);
            assert_eq!(on(Keyboard::Mac), mac, "{keys} on a Mac");
            assert_eq!(on(Keyboard::Other), other, "{keys} elsewhere");
        }
    }
}
