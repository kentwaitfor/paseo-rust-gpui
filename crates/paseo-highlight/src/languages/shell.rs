//! Shell scripts, after CodeMirror's `shell` mode.

use crate::stream::{Kind, Line, Mode, is_digit, is_word, regex, words};

/// The parts of the code around the next token. In the outermost one they are plain commands.
#[derive(Default)]
pub struct Shell(Vec<Inside>);

#[derive(Clone)]
enum Inside {
    Quoted(Quote),
    /// Right before the quote.
    BeforeQuote(Quote),
    /// Right after a `$`.
    Dollar,
    /// Up to a line that is only this word.
    HereDocument(Option<String>),
}

#[derive(Clone, Copy)]
struct Quote {
    open: char,
    kind: Kind,
}

impl Mode for Shell {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        match self.0.last().cloned() {
            None => self.command(line),
            Some(Inside::Quoted(quote)) => self.quoted(line, quote),
            Some(Inside::BeforeQuote(quote)) => {
                self.replace(Inside::Quoted(quote));
                line.next();
                self.token(line)
            }
            Some(Inside::Dollar) => self.dollar(line),
            Some(Inside::HereDocument(end)) => {
                if line.is_at_start() && end.is_some_and(|end| line.is(&end)) {
                    self.0.pop();
                }
                line.skip_to_end();
                Some(Kind::String)
            }
        }
    }
}

impl Shell {
    fn replace(&mut self, inside: Inside) {
        self.0.pop();
        self.0.push(inside);
    }

    fn command(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat_space() {
            return None;
        }
        let is_first = line.is_at_start();
        let c = line.next()?;
        match c {
            '\\' => {
                line.next();
                return None;
            }
            '\'' | '"' | '`' => {
                let kind = if c == '`' { Kind::Quote } else { Kind::String };
                self.0.push(Inside::Quoted(Quote { open: c, kind }));
                return self.token(line);
            }
            '#' => {
                let is_meta = is_first && line.eat('!');
                line.skip_to_end();
                return Some(if is_meta { Kind::Meta } else { Kind::Comment });
            }
            '$' => {
                self.0.push(Inside::Dollar);
                return self.token(line);
            }
            '+' | '=' => return Some(Kind::Operator),
            '-' => {
                line.eat('-');
                line.eat_while(is_word);
                return Some(Kind::Attribute);
            }
            '<' => {
                if line.eat_text("<<") {
                    return Some(Kind::Operator);
                }
                let start = regex!(r#"^<-?\s*(?:['"]([^'"]*)['"]|([^'"\s]*))"#);
                if let Some([quoted, plain]) = line.eat_groups(start) {
                    let end = quoted.filter(|end| !end.is_empty()).or(plain);
                    self.0.push(Inside::HereDocument(end));
                    return Some(Kind::String);
                }
            }
            '0'..='9' => {
                line.eat_while(is_digit);
                if !line.peek().is_some_and(is_word) {
                    return Some(Kind::Number);
                }
            }
            _ => {}
        }
        line.eat_while(|c| is_word(c) || c == '-');
        let word = line.current();
        if line.peek() == Some('=') && word.contains(is_word) {
            return Some(Kind::Definition);
        }
        let word = word.as_str();
        if words!("true false").contains(word) {
            Some(Kind::Atom)
        } else if words!("if then do else elif while until for in esac fi fin fil done exit set unset export \
            function").contains(word) {
            Some(Kind::Keyword)
        } else if words!("ab awk bash beep cat cc cd chown chmod chroot clear cp curl cut diff echo find gawk gcc \
            get git grep hg kill killall ln ls make mkdir openssl mv nc nl node npm ping ps restart \
            rm rmdir sed service sh shopt shred source sort sleep ssh start stop su sudo svn tee \
            telnet top touch vi vim wall wc wget who write yes zsh").contains(word) {
            Some(Kind::Builtin)
        } else {
            None
        }
    }

    fn quoted(&mut self, line: &mut Line, quote: Quote) -> Option<Kind> {
        let Quote { open, kind } = quote;
        let close = match open {
            '(' => ')',
            '{' => '}',
            open => open,
        };
        let mut is_escaped = false;
        while let Some(c) = line.next() {
            if c == close && !is_escaped {
                self.0.pop();
                break;
            }
            if c == '$' && !is_escaped && open != '\'' && line.peek() != Some(close) {
                line.back_up(1);
                self.0.push(Inside::Dollar);
                break;
            }
            if !is_escaped && open != close && c == open {
                self.0.push(Inside::Quoted(quote));
                continue;
            }
            if !is_escaped && matches!(c, '\'' | '"') && !matches!(open, '\'' | '"') {
                let inner = Quote {
                    open: c,
                    kind: Kind::String,
                };
                self.0.push(Inside::BeforeQuote(inner));
                line.back_up(1);
                break;
            }
            is_escaped = !is_escaped && c == '\\';
        }
        Some(kind)
    }

    fn dollar(&mut self, line: &mut Line) -> Option<Kind> {
        if self.0.len() > 1 {
            line.eat('$');
        }
        let c = line.next();
        if let Some(open @ ('\'' | '"' | '(' | '{')) = c {
            let kind = match open {
                '(' => Kind::Quote,
                '{' => Kind::Definition,
                _ => Kind::String,
            };
            self.replace(Inside::Quoted(Quote { open, kind }));
            return self.token(line);
        }
        if !c.is_some_and(is_digit) {
            line.eat_while(is_word);
        }
        self.0.pop();
        Some(Kind::Definition)
    }
}
