//! Where to go for what somebody wrote as a line.

use std::sync::Arc;

use super::Text;

/// The text and the place in it when somebody was asked for a line. As in the original, that is what the answer is about,
/// also if there is another text by then.
#[derive(Debug, Clone)]
pub struct Origin {
    text: Arc<Text>,
    head: usize,
}

impl Origin {
    pub fn new(text: Arc<Text>, head: usize) -> Self {
        Self { text, head }
    }

    pub fn line(&self) -> usize {
        self.text.line_at(self.head) + 1
    }

    /// The place in the text of `now` that is as many letters from its start as the one in the text of then.
    pub fn place(&self, now: &Text, written: &str) -> Option<usize> {
        let place = place(&self.text, self.head, written)?;
        let (then, now) = (self.text.whole(), now.whole());
        if now.get(..place) == Some(&then[..place]) {
            return Some(place);
        }
        let letters = then[..place].encode_utf16().count();
        let mut passed = 0;
        let ends = now.char_indices().map(|(at, letter)| {
            passed += letter.len_utf16();
            (at + letter.len_utf8(), passed)
        });
        let mut places = std::iter::once((0, 0)).chain(ends);
        Some(places.find(|(_, passed)| *passed >= letters)?.0)
    }
}

/// `None` if nobody can tell what was meant. A line can be a number, one with a sign for so many lines on from `head`, or
/// a percentage of the text, and after a colon there can be how many letters come before the place in it.
pub fn place(text: &Text, head: usize, written: &str) -> Option<usize> {
    let (sign, rest) = match written.as_bytes().first() {
        Some(b'+') => (Some(1.), &written[1..]),
        Some(b'-') => (Some(-1.), &written[1..]),
        _ => (None, written),
    };
    let (number, rest) = number(rest);
    let (column, rest) = match rest.strip_prefix(':') {
        Some(rest) => {
            let (column, rest) = self::number(rest);
            (column?, rest)
        }
        None => (0., rest),
    };
    let is_share = match rest {
        "" => false,
        "%" => true,
        _ => return None,
    };
    let (now, all) = (text.line_at(head) as f64 + 1., text.line_count() as f64);
    let line = match (number, sign) {
        (None, _) => now,
        (Some(share), sign) if is_share => {
            let share = share / 100.;
            let share = sign.map_or(share, |sign| share * sign + now / all);
            (all * share + 0.5).floor()
        }
        (Some(lines), Some(sign)) => now + lines * sign,
        (Some(line), None) => line,
    };
    let range = text.range(line.clamp(1., all) as usize - 1);
    let mut passed = 0.;
    let letters = text.whole()[range.clone()].char_indices();
    let mut starts = letters.map(|(at, letter)| {
        passed += letter.len_utf16() as f64;
        (at, passed)
    });
    let at = starts.find(|(_, end)| *end > column);
    Some(at.map_or(range.end, |(at, _)| range.start + at))
}

/// The digits that a text starts with, and what follows them.
fn number(text: &str) -> (Option<f64>, &str) {
    let end = text
        .find(|letter: char| !letter.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, rest) = text.split_at(end);
    (digits.parse().ok(), rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As CodeMirror does, whose `gotoLine` was asked the same.
    #[test]
    fn a_line_can_be_written_in_several_ways() {
        let lines: Vec<_> = (1..=10).map(|line| format!("line {line}")).collect();
        let text = Text::new(lines.join("\n").into());
        let head = text.range(3).start + 2;
        for (written, expected) in [
            ("7", Some((7, 0))),
            ("7:3", Some((7, 3))),
            ("7:99", Some((7, 6))),
            (":2", Some((4, 2))),
            ("", Some((4, 0))),
            ("+2", Some((6, 0))),
            ("-2:1", Some((2, 1))),
            ("-9", Some((1, 0))),
            ("0", Some((1, 0))),
            ("99999999999999999999999", Some((10, 0))),
            ("50%", Some((5, 0))),
            ("25%", Some((3, 0))),
            ("+20%", Some((6, 0))),
            ("-20%:2", None),
            ("-20:2%", Some((2, 2))),
            ("%", Some((4, 0))),
            ("+", Some((4, 0))),
            ("7:", None),
            ("a", None),
            (" 7", None),
        ] {
            let found = place(&text, head, written).map(|place| {
                let line = text.line_at(place);
                (line + 1, place - text.range(line).start)
            });
            assert_eq!(found, expected, "{written}");
        }
        let wide = Text::new("😀a".into());
        assert_eq!(place(&wide, 0, "1:2"), Some(4));
    }

    #[test]
    fn a_line_is_one_of_the_text_from_when_it_was_asked_for() {
        let origin = Origin::new(Arc::new(Text::new("é\nb\nc".into())), 3);
        assert_eq!(origin.line(), 2);
        for (now, expected) in [
            ("é\nb\nc", Some(5)),
            ("new\né\nb\nc", Some(4)),
            ("😀😀", Some(8)),
            ("a", None),
        ] {
            assert_eq!(
                origin.place(&Text::new(now.into()), "+1"),
                expected,
                "{now}"
            );
        }
    }
}
