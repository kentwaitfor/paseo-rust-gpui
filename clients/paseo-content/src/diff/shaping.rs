//! How wide text is. A font can draw several letters as one, so a text may be narrower than its letters.

/// Measures text in the font of the code.
pub trait Ruler {
    fn width(&self, text: &str) -> f64;

    /// How far the text reaches after each of its letters.
    fn ends(&self, letters: &[&str]) -> Vec<f64> {
        let mut text = String::new();
        let ends = letters.iter().map(|letter| {
            text.push_str(letter);
            self.width(&text)
        });
        ends.collect()
    }
}

/// Longer text is measured in parts, so that the time does not grow with the square of its length.
const LONGEST: usize = 64;
/// How many letters earlier a part may end, to end where a font does not join letters.
const EARLIER: usize = 16;

/// Whether a font may draw some letters of the text as one.
pub fn may_join(text: &str) -> bool {
    const JOINED: [&str; 9] = ["==", "!=", "=>", "<=", ">=", "->", "::", "++", "--"];
    let is_plain = |byte: u8| matches!(byte, b' '..=b'~' | b'\t');
    !text.bytes().all(is_plain) || JOINED.iter().any(|signs| text.contains(signs))
}

/// How far the text reaches after each of its letters.
pub fn ends(ruler: &impl Ruler, letters: &[&str]) -> Vec<f64> {
    let mut all = Vec::with_capacity(letters.len());
    let mut start = 0.;
    for part in parts(letters) {
        let from = all.len();
        if may_join(&part.concat()) {
            all.extend(ruler.ends(part).into_iter().map(|end| start + end));
        } else {
            let mut end = 0.;
            all.extend(part.iter().map(|letter| {
                end += ruler.width(letter);
                start + end
            }));
        }
        debug_assert_eq!(all.len(), from + part.len());
        start = all.last().copied().unwrap_or(start);
    }
    all
}

pub fn width(ruler: &impl Ruler, letters: &[&str]) -> f64 {
    let widths = parts(letters).map(|part| {
        let text = part.concat();
        if may_join(&text) {
            ruler.width(&text)
        } else {
            part.iter().map(|letter| ruler.width(letter)).sum()
        }
    });
    widths.sum()
}

fn parts<'a, 'b>(letters: &'a [&'b str]) -> impl Iterator<Item = &'a [&'b str]> {
    let mut rest = letters;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let (part, after) = rest.split_at(part_end(rest));
        rest = after;
        Some(part)
    })
}

fn part_end(letters: &[&str]) -> usize {
    if letters.len() <= LONGEST {
        return letters.len();
    }
    let mut ends = (LONGEST - EARLIER + 1..=LONGEST).rev();
    ends.find(|end| stands_alone(letters[end - 1]) && stands_alone(letters[*end]))
        .unwrap_or(LONGEST)
}

fn stands_alone(letter: &str) -> bool {
    letter
        .bytes()
        .all(|byte| matches!(byte, b' '..=b'~') && !b"=!<>+-:&|*/~^?.".contains(&byte))
}
