//! R, after CodeMirror's `r` mode.

use crate::stream::{Kind, Line, Mode, is_word, regex, words};

#[derive(Default)]
pub struct R {
    string: Option<char>,
}

fn is_operator(c: char) -> bool {
    "+-*/^<>=!&|~$:".contains(c)
}

impl Mode for R {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat_space() {
            return None;
        }
        if let Some(quote) = self.string {
            return self.string(line, quote);
        }
        match line.next()? {
            '#' => {
                line.skip_to_end();
                Some(Kind::Comment)
            }
            '0' if line.eat('x') => {
                line.eat_while(|c| c.is_ascii_hexdigit());
                Some(Kind::Number)
            }
            '.' if line.eat_pattern(regex!(r"\d\d*(?:e[+\-]?\d+)?")) => Some(Kind::Number),
            '0'..='9' => {
                line.eat_pattern(regex!(r"\d*(?:\.\d+)?(?:e[+\-]\d+)?L?"));
                Some(Kind::Number)
            }
            quote @ ('\'' | '"') => {
                self.string = Some(quote);
                Some(Kind::String)
            }
            '`' => {
                line.eat_pattern(regex!("[^`]+`"));
                Some(Kind::SpecialString)
            }
            '.' if line.eat_pattern(regex!(r".(?:[.]|\d+)")) => Some(Kind::Keyword),
            'a'..='z' | 'A'..='Z' | '.' => {
                line.eat_while(|c| is_word(c) || c == '.');
                let word = line.current();
                let word = word.as_str();
                Some(
                    if words!(
                        "NULL NA Inf NaN NA_integer_ NA_real_ NA_complex_ NA_character_ TRUE FALSE"
                    )
                    .contains(word)
                    {
                        Kind::Atom
                    } else if words!("if else repeat while function for in next break")
                        .contains(word)
                    {
                        Kind::Keyword
                    } else if words!("list quote bquote eval return call parse deparse")
                        .contains(word)
                    {
                        Kind::Builtin
                    } else {
                        Kind::Variable
                    },
                )
            }
            '%' => {
                if line.skip_to('%') {
                    line.next();
                }
                Some(Kind::SpecialVariable)
            }
            '$' => Some(Kind::Operator),
            c if is_operator(c) => {
                line.eat_while(is_operator);
                Some(Kind::Operator)
            }
            ';' => Some(Kind::Punctuation),
            _ => None,
        }
    }
}

impl R {
    fn string(&mut self, line: &mut Line, quote: char) -> Option<Kind> {
        if line.eat('\\') {
            match line.next() {
                Some('x') => {
                    line.eat_pattern(regex!(i "^[a-f0-9]{2}"));
                }
                Some(c @ ('u' | 'U')) => {
                    if line.eat('{') && line.skip_to('}') {
                        line.next();
                    } else if c == 'u' {
                        line.eat_pattern(regex!(i "^[a-f0-9]{4}"));
                    } else {
                        line.eat_pattern(regex!(i "^[a-f0-9]{8}"));
                    }
                }
                Some('0'..='7') => {
                    line.eat_pattern(regex!("^[0-7]{1,2}"));
                }
                _ => {}
            }
            return Some(Kind::SpecialString);
        }
        while let Some(c) = line.next() {
            if c == quote {
                self.string = None;
                break;
            }
            if c == '\\' {
                line.back_up(1);
                break;
            }
        }
        Some(Kind::String)
    }
}
