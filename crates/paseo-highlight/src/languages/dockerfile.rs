//! Dockerfiles, after CodeMirror's `dockerfile` mode.

use crate::stream::{Kind, Line, Mode, Pattern, regex};

#[derive(Default)]
pub struct Dockerfile {
    state: State,
    /// Tokens that are already found, with their lengths. The first is the last here.
    pending: Vec<(usize, Option<Kind>)>,
}

#[derive(Clone, Copy, Default)]
enum State {
    #[default]
    Start,
    From,
    Array,
    Expose,
    Arguments,
    Single,
    Double,
}

impl Mode for Dockerfile {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        if let Some((length, kind)) = self.pending.pop() {
            line.pos += length;
            return kind;
        }
        match self.state {
            State::Start => self.start(line),
            State::From => {
                self.state = State::Start;
                if !line.eat_pattern(regex!(r"\s*$"))
                    && !self.parts(line, regex!(r"(\s*)(#.*)$"), Kind::Invalid)
                {
                    self.parts(line, regex!(i r"(\s*\S+\s+)(as)"), Kind::Keyword);
                }
                None
            }
            State::Array => {
                if line.eat(']') {
                    self.state = State::Start;
                    return None;
                }
                if line.eat_pattern(regex!(r#""(?:[^\\"]|\\.)*"?"#)) {
                    return Some(Kind::String);
                }
                line.next();
                None
            }
            State::Expose => {
                let is_number = line.eat_pattern(regex!(r"\d+"));
                if !is_number {
                    line.eat_pattern(regex!(r"[^\d]+"));
                }
                if line.is_at_end() {
                    self.state = State::Start;
                }
                is_number.then_some(Kind::Number)
            }
            State::Arguments => self.arguments(line),
            State::Single => self.string(line, regex!(r"(?:[^\\']|\\.)"), '\''),
            State::Double => self.string(line, regex!(r#"(?:[^\\"]|\\.)"#), '"'),
        }
    }
}

macro_rules! instructions {
    ($before:literal, $after:literal) => {
        regex!(i concat!(
            $before,
            "(from|expose|run|cmd|entrypoint|shell|arg|from|maintainer|label|env|add|copy|volume|user",
            "|workdir|onbuild|stopsignal|healthcheck|shell)",
            $after,
        ))
    };
}

impl Dockerfile {
    /// Splits what fits the pattern, which is something, the part of the given kind and something else. A comment
    /// after that is an error.
    fn parts(&mut self, line: &mut Line, pattern: &Pattern, kind: Kind) -> bool {
        let start = line.pos;
        let Some([before, part]) = line.eat_groups(pattern) else {
            return false;
        };
        let length = |text: Option<String>| text.map_or(0, |text| text.encode_utf16().count());
        let (before, part) = (length(before), length(part));
        let rest = &line.text[start + before + part..line.pos];
        let space = rest
            .iter()
            .position(|c| *c == u16::from(b'#'))
            .unwrap_or(rest.len());
        let comment = rest.len() - space;
        line.pos = start + before;
        if comment > 0 {
            self.pending.push((comment, Some(Kind::Invalid)));
        }
        if space > 0 {
            self.pending.push((space, None));
        }
        self.pending.push((part, Some(kind)));
        true
    }

    fn start(&mut self, line: &mut Line) -> Option<Kind> {
        if !line.is_at_start() {
            line.next();
            return None;
        }
        if line.eat_pattern(regex!(r"^\s*#.*$")) {
            return Some(Kind::Comment);
        }
        let patterns = [
            (regex!(i r"^(\s*)\b(from)\b"), State::From),
            (instructions!(r"^(\s*)", r"(\s*)(#.*)?$"), State::Start),
            (
                regex!(i r"^(\s*)(run|cmd|entrypoint|shell)(\s+\[)"),
                State::Array,
            ),
            (regex!(i r"^(\s*)(expose)(\s+)"), State::Expose),
            (instructions!(r"^(\s*)", r"(\s+)"), State::Arguments),
        ];
        for (pattern, next) in patterns {
            if self.parts(line, pattern, Kind::Keyword) {
                self.state = next;
                return None;
            }
        }
        line.next();
        None
    }

    fn arguments(&mut self, line: &mut Line) -> Option<Kind> {
        if line.is_at_start() && line.eat_pattern(regex!(r"^\s*#.*$")) {
            return Some(Kind::Comment);
        }
        let strings = [
            (regex!(r#""(?:[^\\"]|\\.)*"?$"#), State::Start),
            (regex!("\""), State::Double),
            (regex!(r"'(?:[^\\']|\\.)*'?$"), State::Start),
            (regex!("'"), State::Single),
        ];
        for (pattern, next) in strings {
            if line.eat_pattern(pattern) {
                self.state = next;
                return Some(Kind::String);
            }
        }
        // A backslash at the end of the line keeps it going.
        if !line.eat_pattern(regex!(r#"[^#"']+[\\`]$"#)) {
            let is_text = line.eat_pattern(regex!(r#"[^#"']+"#));
            if !is_text || line.is_at_end() {
                self.state = State::Start;
            }
        }
        None
    }

    fn string(&mut self, line: &mut Line, inside: &Pattern, quote: char) -> Option<Kind> {
        if line.eat_pattern(inside) {
            return Some(Kind::String);
        }
        if line.eat(quote) {
            self.state = State::Arguments;
            return Some(Kind::String);
        }
        line.next();
        None
    }
}
