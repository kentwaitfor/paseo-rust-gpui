//! SQL, after the standard one of CodeMirror's `sql` mode.

use crate::stream::{Kind, Line, Mode, is_word, regex, words};

#[derive(Clone, Copy, Default)]
pub enum Sql {
    #[default]
    Code,
    Quoted(char),
    /// With the number of open comments.
    Comment(usize),
}

fn is_operator(c: char) -> bool {
    "*+-%<>!=&|~^/".contains(c)
}

fn is_punctuation(c: char) -> bool {
    matches!(c, ';' | '.' | ',' | ':')
}

impl Mode for Sql {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        match *self {
            Sql::Code => self.code(line),
            Sql::Quoted(quote) => self.quoted(line, quote),
            Sql::Comment(depth) => self.comment(line, depth),
        }
    }
}

impl Sql {
    fn code(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat_space() {
            return None;
        }
        let c = line.next()?;
        match c {
            '0' if line.eat_pattern(regex!("^[xX][0-9a-fA-F]+"))
                || line.eat_pattern(regex!("^b[01]*")) =>
            {
                return Some(Kind::Number);
            }
            'x' | 'X' if line.eat_pattern(regex!("^'[0-9a-fA-F]*'")) => return Some(Kind::Number),
            'b' | 'B' if line.eat_pattern(regex!("^'[01]+'")) => return Some(Kind::Number),
            '0'..='9' => {
                line.eat_pattern(regex!(r"^[0-9]*(\.[0-9]+)?([eE][-+]?[0-9]+)?"));
                return Some(Kind::Number);
            }
            '?' if line.eat_space() || line.is_at_end() || line.eat(';') => {
                return Some(Kind::MacroName);
            }
            '\'' | '"' => return self.quoted(line, c),
            '-' if line.eat('-') => {
                line.skip_to_end();
                return Some(Kind::Comment);
            }
            '/' if line.eat('*') => return self.comment(line, 1),
            '.' => {
                if line.eat_while(|c| c == '.') {
                    return None;
                }
                let is_table = line.eat_while(|c| is_word(c) || matches!(c, '$' | '#'));
                return is_table.then_some(Kind::Type);
            }
            '{' | '}' | '(' | ')' | '[' | ']' => return Some(Kind::Bracket),
            c if is_operator(c) => {
                line.eat_while(is_operator);
                return Some(Kind::Operator);
            }
            c if is_punctuation(c) => {
                line.eat_while(is_punctuation);
                return Some(Kind::Punctuation);
            }
            _ => {}
        }
        line.eat_while(is_word);
        let word = line.current().to_lowercase();
        let word = word.as_str();
        if matches!(word, "date" | "time" | "timestamp")
            && (line.eat_pattern(regex!("^( )+'[^']*'"))
                || line.eat_pattern(regex!("^( )+\"[^\"]*\"")))
        {
            return Some(Kind::Number);
        }
        if matches!(word, "false" | "true" | "null" | "unknown") {
            Some(Kind::Atom)
        } else if words!("bool boolean bit blob enum long longblob longtext medium mediumblob mediumint mediumtext \
            time timestamp tinyblob tinyint tinytext text bigint int int1 int2 int3 int4 int8 \
            integer float float4 float8 double char varbinary varchar varcharacter precision real \
            date datetime year unsigned signed decimal numeric").contains(word) {
            Some(Kind::Type)
        } else if words!("alter and as asc between by count create delete desc distinct drop from group having in \
            insert into is join like not on or order select set table union update values where \
            limit begin").contains(word) {
            Some(Kind::Keyword)
        } else {
            None
        }
    }

    fn quoted(&mut self, line: &mut Line, quote: char) -> Option<Kind> {
        *self = Sql::Quoted(quote);
        let mut is_escaped = false;
        while let Some(c) = line.next() {
            if c == quote && !is_escaped {
                *self = Sql::Code;
                break;
            }
            is_escaped = !is_escaped && c == '\\';
        }
        Some(Kind::String)
    }

    fn comment(&mut self, line: &mut Line, depth: usize) -> Option<Kind> {
        let depth = match line.eat_groups(regex!(r"^.*?(\/\*|\*\/)")) {
            None => {
                line.skip_to_end();
                depth
            }
            Some([Some(mark)]) if mark == "/*" => depth + 1,
            Some(_) => depth - 1,
        };
        *self = if depth == 0 {
            Sql::Code
        } else {
            Sql::Comment(depth)
        };
        Some(Kind::Comment)
    }
}
