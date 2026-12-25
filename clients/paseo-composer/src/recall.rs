//! Messages that were sent before, brought back with the arrow keys as in a terminal.

use std::ops::Range;

use paseo_client::chat::{Content, Rows};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    Up,
    Down,
}

/// A message stays recalled for as long as its text is unchanged. After that, the arrows move the
/// caret again.
#[derive(Debug, Default)]
pub struct Recall {
    /// How many messages back it is, and its text.
    recalled: Option<(usize, String)>,
}

impl Recall {
    /// Whether this text is a recalled one that nobody has changed.
    pub fn is_showing(&self, text: &str) -> bool {
        self.recalled.as_ref().is_some_and(|(_, own)| own == text)
    }

    /// What the box says after this key, or `None` if the key is not for this. `sent` has the
    /// newest first.
    pub fn press(
        &mut self,
        arrow: Arrow,
        text: &str,
        selected: &Range<usize>,
        sent: &[String],
    ) -> Option<String> {
        if !selected.is_empty() {
            return None;
        }
        let caret = selected.start;
        // Once it is changed, it is the user's own.
        self.recalled.take_if(|(_, own)| own != text);
        let Some((at, _)) = self.recalled else {
            let starts = arrow == Arrow::Up && text.is_empty();
            return if starts { self.show(sent, 0) } else { None };
        };
        match arrow {
            Arrow::Up if text[..caret].contains('\n') => None,
            Arrow::Up => self.show(sent, at + 1),
            Arrow::Down if text[caret..].contains('\n') => None,
            Arrow::Down if at == 0 => {
                self.recalled = None;
                Some(String::new())
            }
            Arrow::Down => self.show(sent, at - 1),
        }
    }

    fn show(&mut self, sent: &[String], at: usize) -> Option<String> {
        let text = sent.get(at)?.clone();
        self.recalled = Some((at, text.clone()));
        Some(text)
    }
}

/// What the user has sent in this chat, with the newest first and without repetitions.
pub fn sent(rows: &Rows) -> Vec<String> {
    let mut sent: Vec<String> = vec![];
    for row in rows.settled.iter().chain(&rows.live).rev() {
        let Content::Prompt(prompt) = &row.content else {
            continue;
        };
        let is_new = !prompt.text.trim().is_empty() && sent.last() != Some(&prompt.text);
        if is_new {
            sent.push(prompt.text.clone());
        }
    }
    sent
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(recall: &mut Recall, arrow: Arrow, text: &str, caret: usize) -> Option<String> {
        let sent = ["two\nlines", "one"].map(String::from);
        recall.press(arrow, text, &(caret..caret), &sent)
    }

    #[test]
    fn the_arrows_go_through_what_was_sent() {
        let mut recall = Recall::default();
        assert_eq!(press(&mut recall, Arrow::Down, "", 0), None);
        let two = press(&mut recall, Arrow::Up, "", 0).unwrap();
        assert_eq!(two, "two\nlines");
        // The caret first has to leave the text.
        assert_eq!(press(&mut recall, Arrow::Up, &two, two.len()), None);
        assert_eq!(press(&mut recall, Arrow::Up, &two, 1).unwrap(), "one");
        assert_eq!(press(&mut recall, Arrow::Up, "one", 3), None);
        assert_eq!(press(&mut recall, Arrow::Down, "one", 3).unwrap(), two);
        assert_eq!(press(&mut recall, Arrow::Down, &two, 1), None);
        assert_eq!(press(&mut recall, Arrow::Down, &two, 5).unwrap(), "");
        assert_eq!(press(&mut recall, Arrow::Down, "", 0), None);
    }

    #[test]
    fn they_leave_a_text_alone_that_the_user_wrote() {
        let mut recall = Recall::default();
        assert_eq!(press(&mut recall, Arrow::Up, "own", 0), None);
        press(&mut recall, Arrow::Up, "", 0).unwrap();
        assert_eq!(press(&mut recall, Arrow::Up, "two\nlines!", 0), None);
        // Emptied, it starts anew.
        assert_eq!(press(&mut recall, Arrow::Up, "", 0).unwrap(), "two\nlines");
    }
}
