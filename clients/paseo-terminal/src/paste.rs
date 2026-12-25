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

/// A path as a word for the shell of the machine that it is from. As in Paseo, some characters are
/// left out, so a path with these leads nowhere.
pub fn quote_path(path: &str) -> String {
    let mut start = path.chars();
    let is_windows = match (start.next(), start.next(), start.next()) {
        (Some(drive), Some(':'), Some('/' | '\\')) => drive.is_ascii_alphabetic(),
        (Some('\\'), Some('\\'), _) => true,
        _ => false,
    };
    if is_windows {
        return match path.contains(' ') {
            true => format!("\"{path}\""),
            false => path.into(),
        };
    }
    let path = path.replace('\\', r"\\");
    let path = path.replace(|one| "`$|&>~#!^*;<".contains(one), "");
    let escaped = path.replace('\'', r"\'");
    if path.contains('\'') && path.contains('"') {
        format!("$'{escaped}'")
    } else {
        format!("'{escaped}'")
    }
}

/// A name for a file that needs no quotes in a shell.
pub fn plain_name(name: &str) -> String {
    let is_plain = |one: char| one.is_ascii_alphanumeric() || "_.-".contains(one);
    // As many as in JavaScript.
    name.chars()
        .flat_map(|one| match is_plain(one) {
            true => [Some(one), None],
            false => [Some('_'), (one.len_utf16() == 2).then_some('_')],
        })
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_end_as_if_typed() {
        assert_eq!(encode("a\r\nb\nc\r", InputModes::default()), "a\rb\rc\r");
    }

    #[test]
    fn a_path_becomes_a_word() {
        for (path, word) in [
            ("/a b/c.png", "'/a b/c.png'"),
            ("/it's", r"'/it\'s'"),
            ("/it's \"a\"", r#"$'/it\'s "a"'"#),
            ("/a$(b);c", "'/a(b)c'"),
            (r"/a\b", r"'/a\\b'"),
            (r"C:\a.png", r"C:\a.png"),
            (r"C:\a b.png", r#""C:\a b.png""#),
            (r"\\host\a b", r#""\\host\a b""#),
        ] {
            assert_eq!(quote_path(path), word);
        }
    }

    #[test]
    fn a_name_needs_no_quotes() {
        assert_eq!(plain_name("My pic (1)-é😀.png"), "My_pic__1_-___.png");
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
