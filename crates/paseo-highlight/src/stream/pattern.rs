//! Regular expressions as JavaScript has them, as far as the languages here need them.
//!
//! A pattern is only tried where the text starts. It works on UTF-16 units, so a character outside of the basic
//! plane counts as two.

/// One step of a pattern.
#[derive(Clone, Debug)]
enum Op {
    Unit(Set),
    /// Goes on with the first, and later with the second if that fails.
    Split(usize, usize),
    Jump(usize),
    /// Remembers the place, for a group or a loop.
    Save(usize),
    /// Gives up if nothing was read since the place was saved.
    Moved(usize),
    Same(usize),
    Start,
    End,
    WordEdge,
    /// Whether the steps up to `end` fit here, without reading.
    Look {
        wanted: bool,
        end: usize,
    },
    Done,
}

#[derive(Clone, Debug, Default)]
struct Set {
    is_negated: bool,
    ranges: Vec<(u16, u16)>,
}

/// Where a pattern and its groups fit. The first one is the whole.
pub struct Found(Vec<Option<usize>>);

impl Found {
    pub fn length(&self) -> usize {
        self.0[1].unwrap_or(0)
    }

    pub fn group<'t>(&self, text: &'t [u16], index: usize) -> Option<&'t [u16]> {
        Some(&text[self.0[2 * index]?..self.0[2 * index + 1]?])
    }
}

pub struct Pattern {
    ops: Vec<Op>,
    slots: usize,
    ignores_case: bool,
}

/// A pattern that is compiled once. `regex!(i "...")` ignores the case.
macro_rules! regex {
    (i $source:expr) => {
        $crate::stream::pattern::regex!(@ $source, true)
    };
    ($source:expr) => {
        $crate::stream::pattern::regex!(@ $source, false)
    };
    (@ $source:expr, $ignores_case:expr) => {{
        static PATTERN: std::sync::OnceLock<$crate::stream::Pattern> = std::sync::OnceLock::new();
        PATTERN.get_or_init(|| $crate::stream::Pattern::new($source, $ignores_case))
    }};
}
pub(crate) use regex;

fn is_word(unit: Option<&u16>) -> bool {
    unit.is_some_and(|unit| word().has(*unit, false))
}

fn word() -> Set {
    ranges(&[('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')])
}

fn space() -> Set {
    ranges(&[
        ('\t', '\r'),
        (' ', ' '),
        ('\u{a0}', '\u{a0}'),
        ('\u{1680}', '\u{1680}'),
        ('\u{2000}', '\u{200a}'),
        ('\u{2028}', '\u{2029}'),
        ('\u{202f}', '\u{202f}'),
        ('\u{205f}', '\u{205f}'),
        ('\u{3000}', '\u{3000}'),
        ('\u{feff}', '\u{feff}'),
    ])
}

fn ranges(ranges: &[(char, char)]) -> Set {
    Set {
        is_negated: false,
        ranges: ranges
            .iter()
            .map(|(from, to)| (*from as u16, *to as u16))
            .collect(),
    }
}

impl Set {
    fn negated(mut self) -> Self {
        self.is_negated = !self.is_negated;
        self
    }

    /// Adds another set, which may be negated.
    fn add(&mut self, other: Set) {
        if !other.is_negated {
            self.ranges.extend(other.ranges);
            return;
        }
        let mut next = 0;
        let mut taken = other.ranges;
        taken.sort_unstable();
        for (from, to) in taken {
            if from > next {
                self.ranges.push((next, from - 1));
            }
            next = to.saturating_add(1);
        }
        self.ranges.push((next, u16::MAX));
    }

    fn has(&self, unit: u16, ignores_case: bool) -> bool {
        let is_in = |unit: u16| {
            self.ranges
                .iter()
                .any(|(from, to)| (*from..=*to).contains(&unit))
        };
        let other = || {
            let letter = u8::try_from(unit).ok().filter(u8::is_ascii_alphabetic)?;
            Some(u16::from(letter ^ 0x20))
        };
        let found = is_in(unit) || ignores_case && other().is_some_and(is_in);
        found != self.is_negated
    }
}

/// Reads the source of a pattern and writes its steps.
struct Compiler<'a> {
    source: std::iter::Peekable<std::str::Chars<'a>>,
    ops: Vec<Op>,
    groups: usize,
    /// How many places loops remember. They come after the ones of the groups.
    loops: usize,
}

/// Places of loops get their final numbers when all groups are known.
const LOOPS: usize = 1 << 16;

impl Compiler<'_> {
    fn eat(&mut self, c: char) -> bool {
        self.source.next_if_eq(&c).is_some()
    }

    fn alternatives(&mut self) {
        let start = self.ops.len();
        self.sequence();
        if self.eat('|') {
            self.insert(start, Op::Split(start + 1, 0));
            let jump = self.ops.len();
            self.ops.push(Op::Jump(0));
            self.ops[start] = Op::Split(start + 1, jump + 1);
            self.alternatives();
            self.ops[jump] = Op::Jump(self.ops.len());
        }
    }

    /// Makes room for a step. All steps after it are from the current item, so their targets move too.
    fn insert(&mut self, at: usize, op: Op) {
        for op in &mut self.ops[at..] {
            match op {
                Op::Split(a, b) => (*a, *b) = (*a + 1, *b + 1),
                Op::Jump(a) => *a += 1,
                Op::Look { end, .. } => *end += 1,
                _ => {}
            }
        }
        self.ops.insert(at, op);
    }

    fn sequence(&mut self) {
        while let Some(c) = self.source.next_if(|c| !matches!(c, '|' | ')')) {
            let start = self.ops.len();
            self.item(c);
            self.repeats(start);
        }
    }

    fn repeats(&mut self, start: usize) {
        let (least, most) = match self.source.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => {
                self.source.next();
                let mut numbers = String::new();
                while let Some(c) = self.source.next_if(|c| *c != '}') {
                    numbers.push(c);
                }
                let mut counts = numbers.split(',').map(|count| count.parse().ok());
                let least: usize = counts.next().flatten().expect("a count");
                (least, counts.next().unwrap_or(Some(least)))
            }
            _ => return,
        };
        self.source.next();
        let is_lazy = self.eat('?');
        let split = |next, end| {
            if is_lazy {
                Op::Split(end, next)
            } else {
                Op::Split(next, end)
            }
        };

        let item = self.ops.split_off(start);
        for _ in 0..least {
            self.copy(&item, start);
        }
        if let Some(most) = most {
            // Each one stops all that follow it. Trying them one by one would take very long for a large `most`.
            let end = self.ops.len() + (most - least) * (item.len() + 1);
            for _ in least..most {
                let at = self.ops.len();
                self.ops.push(split(at + 1, end));
                self.copy(&item, start);
            }
        } else {
            let slot = LOOPS + self.loops;
            self.loops += 1;
            let at = self.ops.len();
            self.ops.push(split(at + 1, at + item.len() + 4));
            self.ops.push(Op::Save(slot));
            self.copy(&item, start);
            self.ops.push(Op::Moved(slot));
            self.ops.push(Op::Jump(at));
        }
    }

    fn copy(&mut self, item: &[Op], from: usize) {
        let to = self.ops.len();
        let moved = |target: usize| target - from + to;
        self.ops.extend(item.iter().cloned().map(|op| match op {
            Op::Split(a, b) => Op::Split(moved(a), moved(b)),
            Op::Jump(a) => Op::Jump(moved(a)),
            Op::Look { wanted, end } => Op::Look {
                wanted,
                end: moved(end),
            },
            other => other,
        }));
    }

    fn item(&mut self, c: char) {
        let op = match c {
            '^' => Op::Start,
            '$' => Op::End,
            '.' => {
                let line_ends = [('\n', '\n'), ('\r', '\r'), ('\u{2028}', '\u{2029}')];
                Op::Unit(ranges(&line_ends).negated())
            }
            '(' => return self.group(),
            '[' => Op::Unit(self.set()),
            '\\' => match self.source.next().expect("something after a backslash") {
                'b' => Op::WordEdge,
                digit @ '1'..='9' => Op::Same(digit as usize - '0' as usize),
                c => Op::Unit(self.escape(c)),
            },
            c => Op::Unit(ranges(&[(c, c)])),
        };
        self.ops.push(op);
    }

    fn group(&mut self) {
        let mut look = None;
        let mut slot = None;
        if self.eat('?') {
            match self.source.next() {
                Some(':') => {}
                Some(kind @ ('=' | '!')) => {
                    look = Some((kind == '=', self.ops.len()));
                    self.ops.push(Op::Done);
                }
                other => panic!("an unknown kind of group: {other:?}"),
            }
        } else {
            self.groups += 1;
            slot = Some(2 * self.groups);
            self.ops.push(Op::Save(2 * self.groups));
        }
        self.alternatives();
        assert!(self.eat(')'), "a group ends");
        if let Some(slot) = slot {
            self.ops.push(Op::Save(slot + 1));
        }
        if let Some((wanted, at)) = look {
            self.ops.push(Op::Done);
            self.ops[at] = Op::Look {
                wanted,
                end: self.ops.len(),
            };
        }
    }

    fn escape(&mut self, c: char) -> Set {
        let mut code = |length| {
            let digits: String = self.source.by_ref().take(length).collect();
            let unit = u32::from_str_radix(&digits, 16).expect("a code");
            let c = char::from_u32(unit).expect("a character");
            ranges(&[(c, c)])
        };
        match c {
            'd' => ranges(&[('0', '9')]),
            'D' => ranges(&[('0', '9')]).negated(),
            'w' => word(),
            'W' => word().negated(),
            's' => space(),
            'S' => space().negated(),
            't' => ranges(&[('\t', '\t')]),
            'n' => ranges(&[('\n', '\n')]),
            'r' => ranges(&[('\r', '\r')]),
            'x' => code(2),
            'u' => code(4),
            c => ranges(&[(c, c)]),
        }
    }

    fn set(&mut self) -> Set {
        let is_negated = self.eat('^');
        let mut set = Set::default();
        loop {
            let part = match self.source.next().expect("a set ends") {
                ']' => break,
                c => self.set_part(c),
            };
            let [(from, _)] = part.ranges[..] else {
                set.add(part);
                continue;
            };
            let mut ahead = self.source.clone();
            if part.is_negated || ahead.next() != Some('-') || ahead.next() == Some(']') {
                set.add(part);
                continue;
            }
            self.source.next();
            let end = self.source.next().expect("a set ends");
            set.ranges.push((from, self.set_part(end).ranges[0].1));
        }
        set.is_negated = is_negated;
        set
    }

    fn set_part(&mut self, c: char) -> Set {
        if c == '\\' {
            let c = self.source.next().expect("something after a backslash");
            return self.escape(c);
        }
        ranges(&[(c, c)])
    }
}

/// A place to go back to.
enum Back {
    To {
        op: usize,
        at: usize,
    },
    /// What a slot had before.
    Slot(usize, Option<usize>),
}

impl Pattern {
    /// `source` is one of ours, so this panics if it is wrong.
    pub fn new(source: &str, ignores_case: bool) -> Self {
        let mut compiler = Compiler {
            source: source.chars().peekable(),
            ops: Vec::new(),
            groups: 0,
            loops: 0,
        };
        compiler.alternatives();
        assert!(compiler.source.next().is_none(), "a pattern ends");
        compiler.ops.push(Op::Done);
        let first_loop = 2 * (compiler.groups + 1);
        for op in &mut compiler.ops {
            if let Op::Save(slot) | Op::Moved(slot) = op
                && *slot >= LOOPS
            {
                *slot = *slot - LOOPS + first_loop;
            }
        }
        Self {
            ops: compiler.ops,
            slots: first_loop + compiler.loops,
            ignores_case,
        }
    }

    /// Whether the pattern fits at the start of the text.
    pub fn find(&self, text: &[u16]) -> Option<Found> {
        let mut slots = vec![None; self.slots];
        let end = self.run(0, text, 0, &mut slots)?;
        (slots[0], slots[1]) = (Some(0), Some(end));
        Some(Found(slots))
    }

    fn run(
        &self,
        start: usize,
        text: &[u16],
        from: usize,
        slots: &mut [Option<usize>],
    ) -> Option<usize> {
        let mut back = Vec::new();
        let (mut op, mut at) = (start, from);
        loop {
            let mut fits = true;
            match &self.ops[op] {
                Op::Unit(set) => {
                    fits = text
                        .get(at)
                        .is_some_and(|unit| set.has(*unit, self.ignores_case));
                    at += 1;
                    op += 1;
                }
                Op::Split(first, second) => {
                    back.push(Back::To { op: *second, at });
                    op = *first;
                }
                Op::Jump(target) => op = *target,
                Op::Save(slot) => {
                    back.push(Back::Slot(*slot, slots[*slot]));
                    slots[*slot] = Some(at);
                    op += 1;
                }
                Op::Moved(slot) => {
                    fits = slots[*slot] != Some(at);
                    op += 1;
                }
                Op::Same(group) => {
                    if let (Some(from), Some(to)) = (slots[2 * group], slots[2 * group + 1]) {
                        fits = text[at..].starts_with(&text[from..to]);
                        at += to - from;
                    }
                    op += 1;
                }
                Op::Start => {
                    fits = at == 0;
                    op += 1;
                }
                Op::End => {
                    fits = at == text.len();
                    op += 1;
                }
                Op::WordEdge => {
                    let before = at.checked_sub(1).and_then(|at| text.get(at));
                    fits = is_word(before) != is_word(text.get(at));
                    op += 1;
                }
                Op::Look { wanted, end } => {
                    let found = self.run(op + 1, text, at, &mut slots.to_vec());
                    fits = found.is_some() == *wanted;
                    op = *end;
                }
                Op::Done => return Some(at),
            }
            while !fits {
                match back.pop()? {
                    Back::To { op: to, at: place } => {
                        (op, at) = (to, place);
                        fits = true;
                    }
                    Back::Slot(slot, value) => slots[slot] = value,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Pattern;

    fn groups(source: &str, text: &str) -> Option<Vec<Option<String>>> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let pattern = Pattern::new(source, false);
        let found = pattern.find(&text)?;
        let groups = source.matches('(').count() - source.matches("(?").count();
        let group = |index| found.group(&text, index).map(String::from_utf16_lossy);
        Some((0..=groups).map(group).collect())
    }

    fn whole(source: &str, text: &str) -> Option<String> {
        groups(source, text)?.swap_remove(0)
    }

    #[test]
    fn finds_what_javascript_finds() {
        for (source, text, found) in [
            ("a|ab", "ab", Some("a")),
            ("(?:a|ab)$", "ab", Some("ab")),
            ("(?:a|b|cd)*", "abcdx", Some("abcd")),
            ("a{2,3}", "aaaa", Some("aaa")),
            ("a{2}", "a", None),
            (
                "(?:a{0,61}a)?b",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                None,
            ),
            ("a{0,3}?b", "aab", Some("aab")),
            (".*?b", "aabab", Some("aab")),
            ("(?:a*)*b", "aab", Some("aab")),
            ("(?:a?)+", "", Some("")),
            ("[^a-c\\d\\]-]+", "xy1", Some("xy")),
            ("[\\w-]+", "a-b c", Some("a-b")),
            ("[^\\w\\s=]", "é", Some("é")),
            ("\\w+\\b", "ab.", Some("ab")),
            ("a(?=b)", "ab", Some("a")),
            ("a(?!b)", "ab", None),
            ("\\u00e9\\x41", "éA", Some("éA")),
            (".", "\r", None),
            ("..", "😀", Some("😀")),
            ("x", "ax", None),
        ] {
            assert_eq!(
                whole(source, text).as_deref(),
                found,
                "{source} in {text:?}"
            );
        }
    }

    #[test]
    fn keeps_groups() {
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(
            groups("(a)|(b)", "b"),
            Some(vec![some("b"), None, some("b")])
        );
        assert_eq!(
            groups("(`?)a\\1", "`a`"),
            Some(vec![some("`a`"), some("`")])
        );
        assert_eq!(groups("(`?)a\\1", "`a"), None);
    }

    #[test]
    fn a_long_text_needs_no_deep_stack() {
        let text = "a".repeat(200_000);
        assert_eq!(
            whole("(?:a|b)*?$", &text).map(|found| found.len()),
            Some(200_000)
        );
    }
}
