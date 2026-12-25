//! Swift, after CodeMirror's `swift` mode.

use crate::stream::{Kind, Line, Mode, regex, words};

#[derive(Default)]
pub struct Swift {
    /// The parts of the code around the next token.
    inside: Vec<Inside>,
    /// Whether the next name is a definition.
    is_defining: bool,
}

#[derive(Clone, Copy)]
enum Inside {
    /// Code in a string, with the number of open brackets.
    Brackets(usize),
    /// Up to these quotes.
    Quoted(&'static str),
    Comment,
}

impl Mode for Swift {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        let was_defining = std::mem::take(&mut self.is_defining);
        let kind = self.next(line, was_defining);
        if matches!(kind, None | Some(Kind::Comment)) {
            self.is_defining = was_defining;
        }
        kind
    }
}

impl Swift {
    fn next(&mut self, line: &mut Line, was_defining: bool) -> Option<Kind> {
        match self.inside.last().copied() {
            None => self.code(line, was_defining),
            Some(Inside::Brackets(depth)) => {
                let level = self.inside.len() - 1;
                let kind = self.code(line, was_defining);
                if kind != Some(Kind::Punctuation) {
                    return kind;
                }
                match line.current().as_str() {
                    "(" => self.inside[level] = Inside::Brackets(depth + 1),
                    ")" if depth > 0 => self.inside[level] = Inside::Brackets(depth - 1),
                    ")" => {
                        line.back_up(1);
                        self.inside.pop();
                        return self.next(line, false);
                    }
                    _ => {}
                }
                kind
            }
            Some(Inside::Quoted(quotes)) => self.quoted(line, quotes),
            Some(Inside::Comment) => self.comment(line),
        }
    }

    fn code(&mut self, line: &mut Line, was_defining: bool) -> Option<Kind> {
        if line.eat_space() {
            return None;
        }
        if line.eat_text("//") {
            line.skip_to_end();
            return Some(Kind::Comment);
        }
        if line.eat_text("/*") {
            self.inside.push(Inside::Comment);
            return self.comment(line);
        }
        let patterns = [
            (regex!(r"^\#[A-Za-z]+"), Kind::Builtin),
            (
                regex!(r"^@(?:\$\d+|(`?)[_A-Za-z][_A-Za-z$0-9]*\1)"),
                Kind::Attribute,
            ),
            (regex!(r"^\-?0b[01][01_]*"), Kind::Number),
            (regex!(r"^\-?0o[0-7][0-7_]*"), Kind::Number),
            (
                regex!(concat!(
                    r"^\-?0x[\dA-Fa-f][\dA-Fa-f_]*",
                    r"(?:(?:\.[\dA-Fa-f][\dA-Fa-f_]*)?[Pp]\-?\d[\d_]*)?",
                )),
                Kind::Number,
            ),
            (
                regex!(r"^\-?\d[\d_]*(?:\.\d[\d_]*)?(?:[Ee]\-?\d[\d_]*)?"),
                Kind::Number,
            ),
            (
                regex!(r"^\.(?:\$\d+|(`?)[_A-Za-z][_A-Za-z$0-9]*\1)"),
                Kind::Property,
            ),
        ];
        for (pattern, kind) in patterns {
            if line.eat_pattern(pattern) {
                return Some(kind);
            }
        }
        if line.eat_if(|c| "+-/*%=|&<>~^?!".contains(c)).is_some() {
            return Some(Kind::Operator);
        }
        if line.eat_if(|c| ":;,.(){}[]".contains(c)).is_some() {
            line.eat_text("..");
            return Some(Kind::Punctuation);
        }
        let quotes = ["\"\"\"", "\"", "'"];
        if let Some(quotes) = quotes.into_iter().find(|quotes| line.eat_text(quotes)) {
            self.inside.push(Inside::Quoted(quotes));
            return self.quoted(line, quotes);
        }
        if !line.eat_pattern(regex!(r"^\$\d+|(`?)[_A-Za-z][_A-Za-z$0-9]*\1")) {
            line.next();
            return None;
        }
        let word = line.current();
        let word = word.as_str();
        Some(if words!("Array Bool Character Dictionary Double Float Int Int8 Int16 Int32 Int64 Never Optional \
            Set String UInt8 UInt16 UInt32 UInt64 Void").contains(word) {
            Kind::Type
        } else if words!("true false nil self super _").contains(word) {
            Kind::Atom
        } else if words!("_ var let actor class enum extension import protocol struct func typealias \
            associatedtype open public internal fileprivate private deinit init new override self \
            subscript super convenience dynamic final indirect lazy required static unowned \
            unowned(safe) unowned(unsafe) weak as is break case continue default else fallthrough \
            for guard if in repeat switch where while defer return inout mutating nonmutating \
            isolated nonisolated catch do rethrows throw throws async await try didSet get set \
            willSet assignment associativity infix left none operator postfix precedence \
            precedencegroup prefix right Any AnyObject Type dynamicType Self Protocol __COLUMN__ \
            __FILE__ __FUNCTION__ __LINE__").contains(word) {
            self.is_defining = words!("var let actor class enum extension import protocol struct func typealias \
                associatedtype for").contains(word);
            Kind::Keyword
        } else if was_defining {
            Kind::Definition
        } else {
            Kind::Variable
        })
    }

    fn quoted(&mut self, line: &mut Line, quotes: &str) -> Option<Kind> {
        let mut is_escaped = false;
        while !line.is_at_end() {
            if !is_escaped && line.eat_text(quotes) {
                self.inside.pop();
                return Some(Kind::String);
            }
            let c = line.next();
            if is_escaped && c == Some('(') {
                self.inside.push(Inside::Brackets(0));
                return Some(Kind::String);
            }
            is_escaped = !is_escaped && c == Some('\\');
        }
        if quotes.len() == 1 {
            self.inside.pop();
        }
        Some(Kind::String)
    }

    fn comment(&mut self, line: &mut Line) -> Option<Kind> {
        while let Some(c) = line.next() {
            if c == '/' && line.eat('*') {
                self.inside.push(Inside::Comment);
            } else if c == '*' && line.eat('/') {
                self.inside.pop();
                break;
            }
        }
        Some(Kind::Comment)
    }
}
