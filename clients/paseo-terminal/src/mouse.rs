//! What the mouse sends to a program that asked for it.

use crate::keyboard::Modifiers;

/// Which events the program wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tracking {
    #[default]
    Off,
    /// Mode 9: only presses, without modifiers.
    Presses,
    /// Mode 1000: also releases and the wheel.
    Buttons,
    /// Mode 1002: also moves with a button down.
    Drags,
    /// Mode 1003: everything.
    Moves,
}

/// How the program wants to read them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    /// One byte for each number.
    #[default]
    Bytes,
    /// Mode 1006.
    Sgr,
    /// Mode 1016: places in pixels.
    SgrPixels,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Press(Button),
    Release(Button),
    Move(Option<Button>),
    WheelUp,
    WheelDown,
}

/// Where the mouse is. All count from zero at the top left of the first cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub column: u32,
    pub row: u32,
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub action: Action,
    pub place: Place,
    pub modifiers: Modifiers,
}

/// Writes the reports for one terminal.
#[derive(Debug, Default)]
pub struct Reporter {
    last: Option<Event>,
}

impl Reporter {
    /// What to send, if anything.
    ///
    /// Paseo sends nothing to programs that want bytes. Its terminal makes the report, but the app
    /// does not listen to that kind.
    pub fn report(
        &mut self,
        mut event: Event,
        tracking: Tracking,
        encoding: Encoding,
    ) -> Option<String> {
        if matches!(event.action, Action::Move(_))
            && self.last.is_some_and(|last| same(last, event, encoding))
        {
            return None;
        }
        let wanted = match (tracking, event.action) {
            (Tracking::Off, _) => false,
            (Tracking::Presses, action) => matches!(action, Action::Press(_)),
            (Tracking::Buttons, action) => !matches!(action, Action::Move(_)),
            (Tracking::Drags, action) => action != Action::Move(None),
            (Tracking::Moves, _) => true,
        };
        if !wanted {
            return None;
        }
        if tracking == Tracking::Presses {
            event.modifiers = Modifiers::NONE;
        }
        self.last = Some(event);
        let Place { column, row, x, y } = event.place;
        let (across, down) = match encoding {
            Encoding::Bytes => return None,
            Encoding::Sgr => (column + 1, row + 1),
            Encoding::SgrPixels => (x, y),
        };
        let last = match event.action {
            Action::Release(_) => 'm',
            _ => 'M',
        };
        Some(format!("\x1b[<{};{across};{down}{last}", code(event)))
    }
}

fn same(one: Event, other: Event, encoding: Encoding) -> bool {
    let (a, b) = (one.place, other.place);
    let place = match encoding {
        Encoding::SgrPixels => (a.x, a.y) == (b.x, b.y),
        _ => (a.column, a.row) == (b.column, b.row),
    };
    place && (one.action, one.modifiers) == (other.action, other.modifiers)
}

fn code(event: Event) -> u8 {
    let button = |button| match button {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
    };
    let action = match event.action {
        Action::Press(one) | Action::Release(one) => button(one),
        Action::Move(one) => 32 + one.map_or(3, button),
        Action::WheelUp => 64,
        Action::WheelDown => 65,
    };
    action
        + 4 * u8::from(event.modifiers.shift)
        + 8 * u8::from(event.modifiers.alt)
        + 16 * u8::from(event.modifiers.control)
}

/// Adds up small movements of a wheel or a touchpad until they make a line.
#[derive(Debug, Default)]
pub struct Wheel {
    part: f64,
}

/// Movements below this come from a touchpad, which moves too fast otherwise.
const TOUCHPAD: f64 = 50.;
const TOUCHPAD_SPEED: f64 = 0.3;
const FAST: f64 = 5.;

impl Wheel {
    /// The direction to report for a movement, if it is enough. However far it went, it counts
    /// once. `down` is in pixels, as is the height of a line.
    pub fn turn(&mut self, down: f64, modifiers: Modifiers, line: f64) -> Option<Action> {
        if down == 0. || modifiers.shift || line <= 0. {
            return None;
        }
        let fast = modifiers.alt || modifiers.control;
        let mut lines = down * if fast { FAST } else { 1. } / line;
        if down.abs() < TOUCHPAD {
            lines *= TOUCHPAD_SPEED;
        }
        self.part += lines;
        let whole = self.part.abs() >= 1.;
        self.part %= 1.;
        match whole {
            false => None,
            true if down < 0. => Some(Action::WheelUp),
            true => Some(Action::WheelDown),
        }
    }
}

/// What the wheel sends on a screen without history to a program that did not ask for the mouse.
pub fn wheel_as_arrow(up: bool, application_cursor: bool) -> &'static str {
    match (up, application_cursor) {
        (true, true) => "\x1bOA",
        (true, false) => "\x1b[A",
        (false, true) => "\x1bOB",
        (false, false) => "\x1b[B",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Place = Place {
        column: 4,
        row: 9,
        x: 35,
        y: 160,
    };

    fn event(action: Action) -> Event {
        Event {
            action,
            place: PLACE,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn a_program_gets_only_what_it_asked_for() {
        let all = [
            Action::Press(Button::Left),
            Action::Move(Some(Button::Left)),
            Action::Release(Button::Left),
            Action::Move(None),
            Action::WheelDown,
        ];
        let reports = |tracking| {
            let mut reporter = Reporter::default();
            all.map(|action| {
                reporter
                    .report(event(action), tracking, Encoding::Sgr)
                    .is_some()
            })
        };
        assert_eq!(reports(Tracking::Off), [false; 5]);
        assert_eq!(
            reports(Tracking::Presses),
            [true, false, false, false, false]
        );
        assert_eq!(reports(Tracking::Buttons), [true, false, true, false, true]);
        assert_eq!(reports(Tracking::Drags), [true, true, true, false, true]);
        assert_eq!(reports(Tracking::Moves), [true; 5]);
    }

    #[test]
    fn reports_say_what_happened_and_where() {
        let mut reporter = Reporter::default();
        let mut report = |action, modifiers, encoding| {
            let event = Event {
                modifiers,
                ..event(action)
            };
            reporter.report(event, Tracking::Moves, encoding)
        };
        let control = Modifiers {
            control: true,
            ..Modifiers::NONE
        };
        let right = Button::Right;
        for (action, modifiers, encoding, sent) in [
            (
                Action::Press(right),
                control,
                Encoding::Sgr,
                "\x1b[<18;5;10M",
            ),
            (
                Action::Release(right),
                Modifiers::NONE,
                Encoding::Sgr,
                "\x1b[<2;5;10m",
            ),
            (
                Action::Move(None),
                Modifiers::NONE,
                Encoding::SgrPixels,
                "\x1b[<35;35;160M",
            ),
            (
                Action::WheelDown,
                Modifiers::NONE,
                Encoding::Sgr,
                "\x1b[<65;5;10M",
            ),
        ] {
            assert_eq!(report(action, modifiers, encoding).as_deref(), Some(sent));
        }
        assert_eq!(report(Action::WheelUp, control, Encoding::Bytes), None);
    }

    #[test]
    fn a_move_inside_a_cell_is_no_news() {
        let mut reporter = Reporter::default();
        let mut moved = |x, encoding| {
            let place = Place { x, ..PLACE };
            let event = Event {
                place,
                ..event(Action::Move(None))
            };
            reporter.report(event, Tracking::Moves, encoding).is_some()
        };
        assert!(moved(32, Encoding::Sgr));
        assert!(!moved(33, Encoding::Sgr));
        assert!(moved(33, Encoding::SgrPixels));
        assert!(!moved(33, Encoding::SgrPixels));
    }

    #[test]
    fn a_touchpad_needs_more_than_one_movement() {
        let mut wheel = Wheel::default();
        let mut turn = |down| wheel.turn(down, Modifiers::NONE, 15.);
        assert_eq!(
            [turn(20.), turn(20.), turn(20.)],
            [None, None, Some(Action::WheelDown)]
        );
        assert_eq!(turn(-120.), Some(Action::WheelUp));
    }
}
