//! What the program in the terminal asked for about its input.

use crate::kitty_flags::KittyFlags;

const ESC: u8 = 0x1b;

/// The modes that change what keys and pasted text send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputModes {
    pub kitty_flags: KittyFlags,
    /// Windows' own way to report keys.
    pub win32: bool,
    pub application_cursor: bool,
    pub bracketed_paste: bool,
}

impl InputModes {
    /// Whether the program can tell Shift+Enter from Enter.
    pub fn tells_enters_apart(self) -> bool {
        self.kitty_flags.any() || self.win32
    }

    /// Reads what [`Self::preamble`] wrote.
    pub fn from_preamble(preamble: &str) -> Self {
        let mut tracker = ModeTracker::default();
        tracker.feed(preamble.as_bytes());
        tracker.modes()
    }

    /// The bytes that bring a client's own tracker to the same modes.
    pub fn preamble(self) -> String {
        let mut preamble = String::new();
        if self.kitty_flags.any() {
            preamble = format!("\x1b[={};1u", self.kitty_flags);
        }
        for (on, sequence) in [
            (self.win32, "\x1b[?9001h"),
            (self.application_cursor, "\x1b[?1h"),
            (self.bracketed_paste, "\x1b[?2004h"),
        ] {
            if on {
                preamble.push_str(sequence);
            }
        }
        preamble
    }
}

/// Finds the modes in the output of the program.
///
/// It is as simple as Paseo's: it does not know other sequences, so it also believes what stands
/// inside of them, and a reset of the terminal changes nothing.
#[derive(Debug, Clone, Default)]
pub struct ModeTracker {
    modes: InputModes,
    earlier_flags: Vec<KittyFlags>,
    /// The start of a sequence whose end has not come yet.
    begun: Vec<u8>,
}

impl ModeTracker {
    pub fn modes(&self) -> InputModes {
        self.modes
    }

    /// Returns the answers to programs that ask for the flags of the Kitty protocol.
    pub fn feed(&mut self, output: &[u8]) -> Vec<String> {
        let mut answers = vec![];
        let joined;
        let output = if self.begun.is_empty() {
            output
        } else {
            self.begun.extend(output);
            joined = std::mem::take(&mut self.begun);
            &joined
        };
        let mut rest = output;
        while let Some(at) = rest.iter().position(|&byte| byte == ESC) {
            rest = &rest[at..];
            match Sequence::read(rest) {
                Found::Whole(sequence, length) => {
                    if (sequence.prefix, sequence.last) == (Some(b'?'), b'u') {
                        answers.push(format!("\x1b[?{}u", self.modes.kitty_flags));
                    }
                    self.apply(&sequence);
                    rest = &rest[length..];
                }
                Found::Begun => {
                    self.begun = rest.to_vec();
                    break;
                }
                Found::Other => rest = &rest[1..],
            }
        }
        answers
    }

    fn apply(&mut self, sequence: &Sequence) {
        let numbers = &sequence.numbers;
        let number = |at: usize| numbers.get(at).copied().flatten();
        let modes = &mut self.modes;
        match (sequence.prefix, sequence.last) {
            (Some(b'>'), b'u') => {
                self.earlier_flags.push(modes.kitty_flags);
                modes.kitty_flags = sequence.flags.unwrap_or(1.into());
            }
            (Some(b'='), b'u') => {
                modes.kitty_flags = match number(1) {
                    Some(0) => KittyFlags::default(),
                    _ => sequence.flags.unwrap_or_default(),
                };
            }
            (Some(b'<'), b'u') => {
                for _ in 0..number(0).unwrap_or(1).max(1) {
                    let earlier = self.earlier_flags.pop();
                    modes.kitty_flags = earlier.unwrap_or_default();
                    if earlier.is_none() {
                        break;
                    }
                }
            }
            (Some(b'?'), last @ (b'h' | b'l')) => {
                for mode in numbers.iter().flatten() {
                    match mode {
                        1 => modes.application_cursor = last == b'h',
                        2004 => modes.bracketed_paste = last == b'h',
                        9001 => modes.win32 = last == b'h',
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

struct Sequence {
    prefix: Option<u8>,
    numbers: Vec<Option<u32>>,
    /// The first of the numbers, if they are flags.
    flags: Option<KittyFlags>,
    last: u8,
}

enum Found {
    /// With its length.
    Whole(Sequence, usize),
    Begun,
    Other,
}

impl Sequence {
    /// Reads from an ESC on.
    fn read(output: &[u8]) -> Found {
        // A lone ESC at the end is lost, as in Paseo.
        let Some(rest) = output.strip_prefix(&[ESC, b'[']) else {
            return Found::Other;
        };
        let prefix = rest.first().copied().filter(|byte| b"<>=?".contains(byte));
        let start = 2 + usize::from(prefix.is_some());
        let is_number = |byte: &u8| byte.is_ascii_digit() || *byte == b';';
        let digits = output[start..].iter().take_while(|byte| is_number(byte));
        let end = start + digits.count();
        let Some(&last) = output.get(end) else {
            return Found::Begun;
        };
        if last != b'u' && !(prefix == Some(b'?') && matches!(last, b'h' | b'l')) {
            return Found::Other;
        }
        let numbers = output[start..end].split(|&byte| byte == b';');
        let flags = numbers.clone().next().and_then(KittyFlags::read);
        let sequence = Self {
            prefix,
            numbers: numbers.map(number).collect(),
            flags,
            last,
        };
        Found::Whole(sequence, end + 1)
    }
}

/// `None` if there is none. No mode is beyond the largest.
fn number(digits: &[u8]) -> Option<u32> {
    if digits.is_empty() {
        return None;
    }
    Some(digits.iter().fold(0_u32, |number, digit| {
        number
            .saturating_mul(10)
            .saturating_add(u32::from(digit - b'0'))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sequence_can_come_in_pieces() {
        let mut tracker = ModeTracker::default();
        for piece in ["text \x1b[", "?1;20", "04", "h more"] {
            assert_eq!(tracker.modes(), InputModes::default());
            assert!(tracker.feed(piece.as_bytes()).is_empty());
        }
        let modes = tracker.modes();
        assert!(modes.application_cursor && modes.bracketed_paste);
        assert_eq!(modes.preamble(), "\x1b[?1h\x1b[?2004h");
        assert_eq!(InputModes::from_preamble(&modes.preamble()), modes);
    }

    #[test]
    fn programs_can_ask_for_the_flags() {
        let mut tracker = ModeTracker::default();
        let answers = tracker.feed(b"\x1b[?u\x1b[=5u\x1b[?u");
        assert_eq!(answers, ["\x1b[?0u", "\x1b[?5u"]);
        assert_eq!(tracker.modes().preamble(), "\x1b[=5;1u");
        let answers = tracker.feed(b"\x1b[>9001200425u\x1b[?u");
        assert_eq!(answers, ["\x1b[?9001200425u"]);
        assert_eq!(tracker.modes().preamble(), "\x1b[=9001200425;1u");
    }

    #[test]
    fn programs_can_put_the_earlier_flags_back() {
        let mut tracker = ModeTracker::default();
        let mut flags = |output: &str| {
            tracker.feed(output.as_bytes());
            tracker.modes().kitty_flags.to_string()
        };
        assert_eq!(flags("\x1b[>1u\x1b[>7u"), "7");
        assert_eq!(flags("\x1b[<u"), "1");
        assert_eq!(flags("\x1b[>3u\x1b[<4294967295u"), "0");
        assert_eq!(flags("\x1b[>9001200425u"), "9001200425");
    }
}
