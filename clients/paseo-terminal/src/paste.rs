//! How text gets from the clipboard into a program.

use crate::modes::InputModes;

/// What pasted text sends. A program that asks for it gets marks around the text, and nothing in
/// the text can end them.
pub fn encode(text: &str, modes: InputModes) -> String {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if modes.bracketed_paste {
        format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "\u{241b}"))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_end_as_if_typed() {
        assert_eq!(encode("a\r\nb\nc\r", InputModes::default()), "a\rb\rc\r");
    }

    #[test]
    fn text_cannot_leave_its_marks() {
        let modes = InputModes {
            bracketed_paste: true,
            ..InputModes::default()
        };
        assert_eq!(
            encode("a\x1b[201~rm", modes),
            "\x1b[200~a\u{241b}[201~rm\x1b[201~"
        );
    }
}
