//! Finds the few sequences in the output that rio-vt drops without telling.

/// Where to stop and what to do there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// `CSI ? 6 n`
    CursorQuestion,
    /// `CSI ? 996 n`
    SchemeQuestion,
    /// The codes 53 and 55 of `CSI m`.
    Overline(bool),
    /// `OSC 633`, without its number.
    Shell(String),
    /// `ESC D` or `ESC E` ends with the next byte.
    IndexNext,
    /// `CSI b` ends with the next byte.
    RepeatNext,
    /// `CSI ! p`
    SoftReset,
    /// The control characters U+0084, U+0085 and U+0088.
    Index,
    NextLine,
    TabStop,
}

/// The longest parameters and messages that can mean something here.
const LONGEST: usize = 2048;

#[derive(Debug, Default)]
enum State {
    #[default]
    Text,
    Escape,
    Control(Vec<u8>),
    Command(Vec<u8>),
    /// An ESC, which ended the command.
    CommandEnd,
    Ignored,
    /// The first byte of U+0080 to U+00BF.
    Latin,
}

#[derive(Debug, Default)]
pub struct Finder {
    state: State,
}

impl Finder {
    /// Everything found, with how much of the output comes before it.
    pub fn find(&mut self, output: &[u8]) -> Vec<(usize, Found)> {
        let mut found = vec![];
        let mut at = 0;
        while at < output.len() {
            if matches!(self.state, State::Text) {
                let next = output[at..].iter().position(|byte| {
                    // Almost all output is text, so this is what decides the speed.
                    *byte == 0x1b || *byte == 0xc2
                });
                let Some(next) = next else { break };
                at += next;
            }
            let byte = output[at];
            let state = std::mem::take(&mut self.state);
            self.state = next(state, byte, at, &mut found);
            at += 1;
        }
        found
    }
}

/// `at` is where the byte is.
fn next(state: State, byte: u8, at: usize, found: &mut Vec<(usize, Found)>) -> State {
    const CANCEL: u8 = 0x18;
    const SUBSTITUTE: u8 = 0x1a;
    let end = at + 1;
    match (state, byte) {
        (State::Command(message), 0x07) => {
            found.extend(shell(&message).map(|shell| (end, shell)));
            State::Text
        }
        (State::Command(message), 0x1b) => {
            found.extend(shell(&message).map(|shell| (end, shell)));
            State::CommandEnd
        }
        (_, 0x1b) => State::Escape,
        (State::Control(_) | State::Command(_) | State::Ignored, CANCEL | SUBSTITUTE) => {
            State::Text
        }

        (State::Text, _) => State::Latin,
        (State::Latin, _) => {
            match byte {
                0x84 => found.push((end, Found::Index)),
                0x85 => found.push((end, Found::NextLine)),
                0x88 => found.push((end, Found::TabStop)),
                _ => {}
            }
            State::Text
        }
        (State::Escape | State::CommandEnd, _) => match byte {
            b'[' => State::Control(vec![]),
            b']' => State::Command(vec![]),
            b'P' | b'X' | b'^' | b'_' => State::Ignored,
            b'D' | b'E' => {
                found.push((at, Found::IndexNext));
                State::Text
            }
            _ => State::Text,
        },
        (State::Control(parameters), 0x40..=0x7e) => {
            control(&parameters, byte, at, found);
            State::Text
        }
        (State::Control(parameters), 0x20..=0x3f) => State::Control(with(parameters, byte)),
        (State::Control(parameters), _) => State::Control(parameters),
        (State::Command(message), _) => State::Command(with(message, byte)),
        (State::Ignored, _) => State::Ignored,
    }
}

fn with(mut bytes: Vec<u8>, byte: u8) -> Vec<u8> {
    if bytes.len() < LONGEST {
        bytes.push(byte);
    }
    bytes
}

fn control(parameters: &[u8], last: u8, at: usize, found: &mut Vec<(usize, Found)>) {
    let end = at + 1;
    match (parameters, last) {
        (b"!", b'p') => found.push((end, Found::SoftReset)),
        (b"?6", b'n') => found.push((end, Found::CursorQuestion)),
        (b"?996", b'n') => found.push((end, Found::SchemeQuestion)),
        (count, b'b') if count.iter().all(|byte| matches!(byte, b'0'..=b'9' | b';')) => {
            found.push((at, Found::RepeatNext));
        }
        ([b'<'..=b'?', ..], _) => {}
        (codes, b'm') => found.extend(overline(codes).map(|on| (end, Found::Overline(on)))),
        _ => {}
    }
}

/// What the codes of one `CSI m` say about the overline.
fn overline(codes: &[u8]) -> Option<bool> {
    let mut codes = codes.split(|byte| *byte == b';');
    let mut on = None;
    while let Some(code) = codes.next() {
        match code {
            b"53" => on = Some(true),
            b"55" => on = Some(false),
            // rio-vt removes it with everything else.
            b"" | b"0" => on = None,
            // The numbers after these are colors.
            b"38" | b"48" | b"58" => {
                let numbers = match codes.next() {
                    Some(b"5") => 1,
                    Some(b"2") => 3,
                    _ => 0,
                };
                for _ in 0..numbers {
                    codes.next();
                }
            }
            _ => {}
        }
    }
    on
}

fn shell(command: &[u8]) -> Option<Found> {
    let message = command.strip_prefix(b"633;")?;
    Some(Found::Shell(String::from_utf8_lossy(message).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_sequences_that_come_in_pieces() {
        let output = "é\x1b[?6n\x1b]633;D;1\x1b\\\x1b[4;53m\u{85}\x1b[2b\x1bD\x1b[!p".as_bytes();
        let whole = Finder::default().find(output);
        assert_eq!(
            whole.iter().map(|(_, found)| found).collect::<Vec<_>>(),
            [
                &Found::CursorQuestion,
                &Found::Shell("D;1".into()),
                &Found::Overline(true),
                &Found::NextLine,
                &Found::RepeatNext,
                &Found::IndexNext,
                &Found::SoftReset,
            ]
        );
        for size in 1..5 {
            let mut finder = Finder::default();
            let mut pieces = vec![];
            for (number, piece) in output.chunks(size).enumerate() {
                let found = finder.find(piece).into_iter();
                pieces.extend(found.map(|(at, found)| (number * size + at, found)));
            }
            assert_eq!(pieces, whole, "in pieces of {size}");
        }
    }

    #[test]
    fn it_ignores_what_only_looks_like_one() {
        for output in [
            "\x1bP\x1b[4;53",
            "\x1bP[?6n",
            "\x1b]2;[?6n\x07",
            "\x1b]633;D\x18",
            "\x1b[>53m",
            "[?6n",
            "\x1b[38:5:53m",
            "\x1b[38;5;53m",
            "\x1b[48;2;1;55;53m",
            "\x1b[53;0m",
        ] {
            assert_eq!(Finder::default().find(output.as_bytes()), [], "{output:?}");
        }
    }
}
