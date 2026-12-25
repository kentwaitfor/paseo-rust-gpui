//! Groovy, after CodeMirror's `groovy` mode.

use crate::stream::{Kind, Line, Mode, is_digit, is_word, regex, words};

pub struct Groovy {
    /// The parts of the code around the next token.
    inside: Vec<Inside>,
    /// Whether a value can come next, so that a slash starts a pattern.
    expects_value: bool,
    is_after_dot: bool,
}

#[derive(Clone, Copy)]
enum Inside {
    /// Code in a string, with the number of open braces.
    Braces(usize),
    /// A name after a `$` in a string.
    Name,
    Comment,
    Quoted {
        quote: char,
        is_triple: bool,
    },
}

impl Default for Groovy {
    fn default() -> Self {
        Self {
            inside: Vec::new(),
            expects_value: true,
            is_after_dot: false,
        }
    }
}

impl Mode for Groovy {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat_space() {
            return None;
        }
        let mut after = None;
        let kind = self.next(line, &mut after);
        if kind != Some(Kind::Comment) {
            self.expects_value = match after {
                Some(After::Value | After::Dot) => true,
                Some(After::Close) => false,
                None => matches!(kind, None | Some(Kind::Operator | Kind::Keyword)),
            };
            self.is_after_dot = after == Some(After::Dot);
        }
        kind
    }
}

/// What a punctuation mark means for the next token.
#[derive(Clone, Copy, PartialEq, Eq)]
enum After {
    Value,
    Dot,
    Close,
}

fn is_name(c: char) -> bool {
    is_word(c) || c == '$'
}

impl Groovy {
    fn next(&mut self, line: &mut Line, after: &mut Option<After>) -> Option<Kind> {
        match self.inside.last_mut() {
            None => self.code(line, after),
            Some(Inside::Braces(depth)) => {
                match line.peek() {
                    Some('}') if *depth == 1 => {
                        self.inside.pop();
                        return self.next(line, after);
                    }
                    Some('}') => *depth -= 1,
                    Some('{') => *depth += 1,
                    _ => {}
                }
                self.code(line, after)
            }
            Some(Inside::Name) => {
                let is_dot = line.eat('.');
                let is_name = !is_dot && line.eat_while(is_name);
                let goes_on = if is_dot {
                    line.eat_if(self::is_name).is_some()
                } else {
                    is_name && line.eat('.')
                };
                if !goes_on {
                    self.inside.pop();
                }
                if !is_dot && !is_name {
                    return self.next(line, after);
                }
                is_name.then_some(Kind::Variable)
            }
            Some(Inside::Comment) => self.comment(line),
            Some(Inside::Quoted { quote, is_triple }) => {
                let (quote, is_triple) = (*quote, *is_triple);
                self.quoted(line, quote, is_triple)
            }
        }
    }

    fn code(&mut self, line: &mut Line, after: &mut Option<After>) -> Option<Kind> {
        let c = line.next()?;
        match c {
            '"' | '\'' => return self.string(line, c),
            '[' | '{' | '(' | ',' | ';' | ':' => {
                *after = Some(After::Value);
                return None;
            }
            '.' => {
                *after = Some(After::Dot);
                return None;
            }
            ']' | '}' | ')' => {
                *after = Some(After::Close);
                return None;
            }
            c if is_digit(c) => {
                line.eat_while(|c| is_word(c) || c == '.');
                return Some(Kind::Number);
            }
            '/' => {
                if line.eat('*') {
                    self.inside.push(Inside::Comment);
                    return self.comment(line);
                }
                if line.eat('/') {
                    line.skip_to_end();
                    return Some(Kind::Comment);
                }
                if self.expects_value {
                    return self.string(line, c);
                }
            }
            '-' if line.eat('>') => {
                *after = Some(After::Value);
                return None;
            }
            _ => {}
        }
        if "+-*&%=<>!?|/~".contains(c) {
            line.eat_while(|c| "+-*&%=<>|~".contains(c));
            return Some(Kind::Operator);
        }
        line.eat_while(is_name);
        if c == '@' {
            line.eat_while(|c| is_name(c) || c == '.');
            return Some(Kind::Meta);
        }
        if self.is_after_dot {
            return Some(Kind::Property);
        }
        if line.eat(':') {
            *after = Some(After::Value);
            return Some(Kind::Property);
        }
        let word = line.current();
        Some(if words!("null true false this").contains(word.as_str()) {
            Kind::Atom
        } else if words!("abstract as assert boolean break byte case catch char class const continue def default \
            do double else enum extends final finally float for goto if implements import in \
            instanceof int interface long native new package private protected public return short \
            static strictfp super switch synchronized threadsafe throw throws trait transient try \
            void volatile while").contains(word.as_str()) {
            Kind::Keyword
        } else {
            Kind::Variable
        })
    }

    fn string(&mut self, line: &mut Line, quote: char) -> Option<Kind> {
        let mut is_triple = false;
        if quote != '/' && line.eat(quote) {
            if !line.eat(quote) {
                return Some(Kind::String);
            }
            is_triple = true;
        }
        self.inside.push(Inside::Quoted { quote, is_triple });
        self.quoted(line, quote, is_triple)
    }

    fn quoted(&mut self, line: &mut Line, quote: char, is_triple: bool) -> Option<Kind> {
        let mut is_escaped = false;
        let mut ends = !is_triple;
        while let Some(c) = line.next() {
            if c == quote && !is_escaped {
                if !is_triple {
                    break;
                }
                if line.eat_text(&String::from_iter([quote, quote])) {
                    ends = true;
                    break;
                }
            }
            if quote == '"' && c == '$' && !is_escaped {
                let inner = if line.eat('{') {
                    Some(Inside::Braces(1))
                } else {
                    line.sees(regex!(r"^\w")).then_some(Inside::Name)
                };
                if let Some(inner) = inner {
                    self.inside.push(inner);
                    return Some(Kind::String);
                }
            }
            is_escaped = !is_escaped && c == '\\';
        }
        if ends {
            self.inside.pop();
        }
        Some(Kind::String)
    }

    fn comment(&mut self, line: &mut Line) -> Option<Kind> {
        if line.skip_past_comment() {
            self.inside.pop();
        }
        Some(Kind::Comment)
    }
}
