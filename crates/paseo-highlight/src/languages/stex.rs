//! LaTeX, after CodeMirror's `stex` mode.

use crate::stream::{Kind, Line, Mode, is_word, regex};

#[derive(Default)]
pub struct Stex {
    state: State,
    /// The commands and brackets around the next token.
    commands: Vec<Command>,
}

#[derive(Clone, Copy, Default)]
enum State {
    #[default]
    Text,
    /// After a command, which can have parameters.
    Parameters,
    /// Up to these characters.
    Math(&'static str),
}

struct Command {
    /// What the brackets after the command have in them, if the original knows it.
    parameters: Option<&'static [Option<Kind>]>,
    brackets: usize,
}

impl Command {
    const OTHER: Self = Self {
        parameters: None,
        brackets: 0,
    };

    fn new(name: &str) -> Self {
        let parameters: &[_] = match name {
            "importmodule" => &[Some(Kind::String), Some(Kind::Builtin)],
            "documentclass" => &[None, Some(Kind::Atom)],
            "usepackage" | "begin" | "end" | "label" | "ref" | "eqref" | "cite" | "bibitem"
            | "Bibitem" | "RBibitem" => &[Some(Kind::Atom)],
            _ => return Self::OTHER,
        };
        Self {
            parameters: Some(parameters),
            brackets: 0,
        }
    }
}

impl Mode for Stex {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        match self.state {
            State::Text => self.text(line),
            State::Parameters => match line.peek()? {
                '{' | '[' => {
                    if let Some(command) = self.commands.last_mut() {
                        command.brackets += 1;
                    }
                    line.next();
                    self.state = State::Text;
                    Some(Kind::Bracket)
                }
                ' ' | '\t' | '\r' => {
                    line.next();
                    None
                }
                _ => {
                    self.state = State::Text;
                    self.commands.pop();
                    self.text(line)
                }
            },
            State::Math(end) => self.math(line, end),
        }
    }

    fn blank_line(&mut self) {
        *self = Self::default();
    }
}

impl Stex {
    fn text(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat_pattern(regex!(r"^\\[a-zA-Z@\xc0-\u1fff\u2060-\uffff]+")) {
            self.commands.push(Command::new(&line.current()[1..]));
            self.state = State::Parameters;
            return Some(Kind::Tag);
        }
        if line.eat_pattern(regex!(r"^\\[$&%#{}_]")) || line.eat_pattern(regex!(r"^\\[,;!\/\\]")) {
            return Some(Kind::Tag);
        }
        let math = [("\\[", "\\]"), ("\\(", "\\)"), ("$$", "$$"), ("$", "$")];
        for (start, end) in math {
            if line.eat_text(start) {
                self.state = State::Math(end);
                return Some(Kind::Keyword);
            }
        }
        match line.next()? {
            '%' => {
                line.skip_to_end();
                Some(Kind::Comment)
            }
            '}' | ']' => {
                if self.commands.is_empty() {
                    return Some(Kind::Invalid);
                }
                self.state = State::Parameters;
                Some(Kind::Bracket)
            }
            '{' | '[' => {
                self.commands.push(Command::OTHER);
                Some(Kind::Bracket)
            }
            '0'..='9' => {
                line.eat_while(|c| is_word(c) || matches!(c, '.' | '%'));
                Some(Kind::Atom)
            }
            _ => {
                line.eat_while(|c| is_word(c) || c == '-');
                let known = |command: &Command| Some((command.parameters?, command.brackets));
                let (parameters, brackets) = self.commands.iter().rev().find_map(known)?;
                *parameters.get(brackets.checked_sub(1)?)?
            }
        }
    }

    fn math(&mut self, line: &mut Line, end: &str) -> Option<Kind> {
        if line.eat_space() {
            return None;
        }
        if line.eat_text(end) {
            self.state = State::Text;
            return Some(Kind::Keyword);
        }
        let patterns = [
            (regex!(r"^\\[a-zA-Z@]+"), Some(Kind::Tag)),
            (regex!("^[a-zA-Z]+"), Some(Kind::SpecialVariable)),
            (regex!(r"^\\[$&%#{}_]"), Some(Kind::Tag)),
            (regex!(r"^\\[,;!\/]"), Some(Kind::Tag)),
            (regex!(r"^[\^_&]"), Some(Kind::Tag)),
            (regex!(r#"^[+\-<>|=,\/@!*:;'"`~#?]"#), None),
            (regex!(r"^(\d+\.\d*|\d*\.\d+|\d+)"), Some(Kind::Number)),
        ];
        for (pattern, kind) in patterns {
            if line.eat_pattern(pattern) {
                return kind;
            }
        }
        match line.next()? {
            '{' | '}' | '[' | ']' | '(' | ')' => Some(Kind::Bracket),
            '%' => {
                line.skip_to_end();
                Some(Kind::Comment)
            }
            _ => Some(Kind::Invalid),
        }
    }
}
