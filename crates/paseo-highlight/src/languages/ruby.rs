//! Ruby, after CodeMirror's `ruby` mode.

use crate::stream::{Kind, Line, Mode, is_digit, is_word, regex, words};

pub struct Ruby {
    /// The parts of the code around the next token.
    inside: Vec<Inside>,
    /// How far this line and the blocks around it are indented.
    indented: isize,
    blocks: Vec<Block>,
    last: Last,
    is_in_parameters: bool,
}

#[derive(Clone)]
enum Inside {
    /// Code in a string, with the number of open braces.
    Braces(usize),
    /// A single name in a string, which may be done.
    Name {
        is_done: bool,
    },
    Quoted(Quoted),
    HereDocument(String),
    Comment,
}

#[derive(Clone, Copy)]
struct Quoted {
    end: char,
    kind: Kind,
    has_code: bool,
    has_escapes: bool,
}

enum Block {
    Indented(isize),
    /// Code in a string that itself ends with a brace.
    Paused,
}

/// The last token, if it matters.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Last {
    #[default]
    Other,
    Dot,
    /// `{` or `do`.
    Open,
    /// `def` or `class`.
    Definition,
}

impl Default for Ruby {
    fn default() -> Self {
        Self {
            inside: Vec::new(),
            indented: 0,
            blocks: vec![Block::Indented(-2)],
            last: Last::Other,
            is_in_parameters: false,
        }
    }
}

fn is_wide(c: char) -> bool {
    c >= '\u{a1}'
}

fn is_letter(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || is_wide(c)
}

fn is_name(c: char) -> bool {
    is_word(c) || is_wide(c)
}

fn is_operator(c: char) -> bool {
    "=+-/*:.^%<>~|".contains(c)
}

impl Mode for Ruby {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        let mut mark = None;
        if line.is_at_start() {
            self.indented = line.indentation() as isize;
        }
        let mut kind = self.next(line, &mut mark);
        let mut last = match mark {
            Some('.') => Last::Dot,
            Some('{') => Last::Open,
            _ => Last::Other,
        };
        let mut starts_block = matches!(mark, Some('(' | '[' | '{'));
        let mut ends_block = matches!(mark, Some(')' | ']' | '}'));
        if kind == Some(Kind::Variable) {
            let word = line.current();
            let word = word.as_str();
            kind = Some(if self.last == Last::Dot {
                Kind::Property
            } else if words!(
                "alias and BEGIN begin break case class def defined? do else elsif END end ensure \
                false for if in module next not or redo rescue retry return self super then true \
                undef unless until when while yield nil raise throw catch fail loop callcc caller \
                lambda proc public protected private require load require_relative extend autoload \
                __END__ __FILE__ __LINE__ __dir__"
            )
            .contains(word)
            {
                Kind::Keyword
            } else if word.starts_with(|c: char| c.is_ascii_uppercase()) {
                Kind::Tag
            } else if self.last == Last::Definition || self.is_in_parameters {
                Kind::Definition
            } else {
                Kind::Variable
            });
            if kind == Some(Kind::Keyword) {
                last = match word {
                    "do" => Last::Open,
                    "def" | "class" => Last::Definition,
                    _ => Last::Other,
                };
                if words!("def class case for while until module catch loop proc begin")
                    .contains(word)
                {
                    starts_block = true;
                } else if word == "end" {
                    ends_block = true;
                } else if matches!(word, "if" | "unless") {
                    starts_block |= line.column() == line.indentation();
                } else if word == "do" {
                    let around = self.blocks.last();
                    starts_block |=
                        matches!(around, Some(Block::Indented(around)) if *around < self.indented);
                }
            }
        }
        if mark.is_some() || kind.is_some_and(|kind| kind != Kind::Comment) {
            self.last = last;
        }
        if mark == Some('|') {
            self.is_in_parameters = !self.is_in_parameters;
        }
        if starts_block {
            self.blocks.push(Block::Indented(self.indented));
        } else if ends_block && self.blocks.len() > 1 {
            self.blocks.pop();
        }
        kind
    }
}

impl Ruby {
    fn next(&mut self, line: &mut Line, mark: &mut Option<char>) -> Option<Kind> {
        match self.inside.last_mut() {
            None => self.code(line, mark),
            Some(Inside::Braces(depth)) => {
                match line.peek() {
                    Some('}') if *depth == 1 => {
                        self.inside.pop();
                        return self.next(line, mark);
                    }
                    Some('}') => *depth -= 1,
                    Some('{') => *depth += 1,
                    _ => {}
                }
                self.code(line, mark)
            }
            Some(Inside::Name { is_done }) => {
                if *is_done {
                    self.inside.pop();
                    return self.next(line, mark);
                }
                *is_done = true;
                self.code(line, mark)
            }
            Some(Inside::Quoted(quoted)) => {
                let quoted = *quoted;
                self.quoted(line, quoted)
            }
            Some(Inside::HereDocument(end)) => {
                line.eat_space();
                if line.eat_text(end) {
                    self.inside.pop();
                } else {
                    line.skip_to_end();
                }
                Some(Kind::String)
            }
            Some(Inside::Comment) => {
                if line.is_at_start() && line.eat_text("=end") && line.is_at_end() {
                    self.inside.pop();
                }
                line.skip_to_end();
                Some(Kind::Comment)
            }
        }
    }

    fn quote(&mut self, line: &mut Line, end: char, kind: Kind, has_code: bool) -> Option<Kind> {
        let quoted = Quoted {
            end,
            kind,
            has_code,
            has_escapes: true,
        };
        self.inside.push(Inside::Quoted(quoted));
        self.quoted(line, quoted)
    }

    fn code(&mut self, line: &mut Line, mark: &mut Option<char>) -> Option<Kind> {
        if line.is_at_start() && line.eat_text("=begin") && line.is_at_end() {
            self.inside.push(Inside::Comment);
            return Some(Kind::Comment);
        }
        if line.eat_space() {
            return None;
        }
        let c = line.next()?;
        match c {
            '`' | '"' => self.quote(line, c, Kind::String, true),
            '\'' => self.quote(line, c, Kind::String, false),
            '/' if is_pattern(line) => self.quote(line, c, Kind::SpecialString, true),
            '/' => Some(Kind::Operator),
            '%' => self.percent(line),
            '#' => {
                line.skip_to_end();
                Some(Kind::Comment)
            }
            '0' => {
                if line.eat('x') {
                    line.eat_while(|c| c.is_ascii_hexdigit());
                } else if line.eat('b') {
                    line.eat_while(|c| matches!(c, '0' | '1'));
                } else {
                    line.eat_while(|c| matches!(c, '0'..='7'));
                }
                Some(Kind::Number)
            }
            '1'..='9' => {
                line.eat_pattern(regex!(r"^[\d_]*(?:\.[\d_]+)?(?:[eE][+\-]?[\d_]+)?"));
                Some(Kind::Number)
            }
            '?' => {
                while line.eat_pattern(regex!(r"^\\[CM]-")) {}
                if line.eat('\\') {
                    line.eat_while(is_word);
                } else {
                    line.next();
                }
                Some(Kind::String)
            }
            ':' => self.symbol(line),
            '@' if line.eat_pattern(regex!(r"^@?[a-zA-Z_\xa1-\uffff]")) => {
                line.eat('@');
                line.eat_while(is_name);
                Some(Kind::Property)
            }
            '$' => {
                if line
                    .eat_if(|c| c.is_ascii_alphabetic() || c == '_')
                    .is_some()
                {
                    line.eat_while(is_word);
                } else if line.eat_if(is_digit).is_some() {
                    line.eat_if(is_digit);
                } else {
                    line.next();
                }
                Some(Kind::SpecialVariable)
            }
            c if is_letter(c) => {
                line.eat_while(is_name);
                line.eat_if(|c| matches!(c, '?' | '!'));
                Some(if line.eat(':') {
                    Kind::Atom
                } else {
                    Kind::Variable
                })
            }
            '|' if self.is_in_parameters || self.last == Last::Open => {
                *mark = Some(c);
                None
            }
            '(' | ')' | '[' | ']' | '{' | '}' | '\\' | ';' => {
                *mark = Some(c);
                None
            }
            '<' => {
                let start = regex!(r#"^<([-~])[\`\"\']?([a-zA-Z_?]\w*)[\`\"\']?(?:;|$)"#);
                if let Some([_, Some(end)]) = line.eat_groups(start) {
                    self.inside.push(Inside::HereDocument(end));
                    return self.next(line, mark);
                }
                line.eat_while(is_operator);
                Some(Kind::Operator)
            }
            '-' if line.eat('>') => Some(Kind::Operator),
            c if is_operator(c) => {
                if !line.eat_while(is_operator) && c == '.' {
                    *mark = Some(c);
                }
                Some(Kind::Operator)
            }
            _ => None,
        }
    }

    /// After a `%`, which can start a string.
    fn percent(&mut self, line: &mut Line) -> Option<Kind> {
        let (kind, has_code) = match line.eat_if(|c| "sWQrwxq".contains(c)) {
            Some('s') => (Kind::Atom, true),
            Some('r') => (Kind::SpecialString, true),
            Some('w' | 'x' | 'q') => (Kind::String, false),
            _ => (Kind::String, true),
        };
        let Some(open) = line.eat_if(|c| !is_word(c) && !crate::stream::is_space(c) && c != '=')
        else {
            return Some(Kind::Operator);
        };
        let quoted = Quoted {
            end: match open {
                '[' => ']',
                '{' => '}',
                '(' => ')',
                open => open,
            },
            kind,
            has_code,
            has_escapes: false,
        };
        self.inside.push(Inside::Quoted(quoted));
        self.quoted(line, quoted)
    }

    fn symbol(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat('\'') {
            return self.quote(line, '\'', Kind::Atom, false);
        }
        if line.eat('"') {
            return self.quote(line, '"', Kind::Atom, true);
        }
        let is_angle = |c| matches!(c, '<' | '>');
        if line.eat_if(is_angle).is_some() {
            line.eat_if(is_angle);
            return Some(Kind::Atom);
        }
        if line.eat_if(|c| "+-*/&|:!".contains(c)).is_some() {
            return Some(Kind::Atom);
        }
        if line
            .eat_if(|c| is_letter(c) || matches!(c, '$' | '@'))
            .is_some()
        {
            line.eat_while(|c| is_name(c) || c == '$');
            line.eat_if(|c| matches!(c, '?' | '!' | '='));
            return Some(Kind::Atom);
        }
        Some(Kind::Operator)
    }

    fn quoted(&mut self, line: &mut Line, quoted: Quoted) -> Option<Kind> {
        if let Some(Block::Paused) = self.blocks.last() {
            self.blocks.pop();
            line.eat('}');
        }
        let mut is_escaped = false;
        while let Some(c) = line.next() {
            if c == quoted.end && !(quoted.has_escapes && is_escaped) {
                self.inside.pop();
                break;
            }
            if quoted.has_code && c == '#' && !is_escaped {
                if line.eat('{') {
                    if quoted.end == '}' {
                        self.blocks.push(Block::Paused);
                    }
                    self.inside.push(Inside::Braces(1));
                    break;
                }
                if matches!(line.peek(), Some('@' | '$')) {
                    self.inside.push(Inside::Name { is_done: false });
                    break;
                }
            }
            is_escaped = !is_escaped && c == '\\';
        }
        Some(quoted.kind)
    }
}

/// Whether a slash that was just read has another one later in the line.
fn is_pattern(line: &Line) -> bool {
    let mut depth = 0;
    let mut is_escaped = false;
    for unit in line.rest() {
        let c = char::from_u32((*unit).into()).unwrap_or_default();
        if is_escaped {
            is_escaped = false;
            continue;
        }
        match c {
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' if depth == 0 => return false,
            ']' | '}' | ')' => depth -= 1,
            '/' if depth == 0 => return true,
            _ => {}
        }
        is_escaped = c == '\\';
    }
    false
}
