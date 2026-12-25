//! Lua, after CodeMirror's `lua` mode.

use crate::stream::{Kind, Line, Mode, is_digit, is_word, regex};

#[derive(Clone, Copy, Default)]
pub enum Lua {
    #[default]
    Normal,
    /// In long brackets with this many equals signs.
    Brackets {
        level: usize,
        kind: Kind,
    },
    Quoted(char),
}

impl Mode for Lua {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat_space() {
            return None;
        }
        match *self {
            Lua::Normal => self.normal(line),
            Lua::Brackets { level, kind } => self.brackets(line, level, kind),
            Lua::Quoted(quote) => self.quoted(line, quote),
        }
    }
}

fn starts_brackets(line: &Line) -> bool {
    matches!(line.peek(), Some('[' | '='))
}

fn level(line: &mut Line) -> usize {
    let start = line.pos;
    line.eat_while(|c| c == '=');
    let level = line.pos - start;
    line.eat('[');
    level
}

impl Lua {
    fn normal(&mut self, line: &mut Line) -> Option<Kind> {
        match line.next()? {
            '-' if line.eat('-') => {
                if line.eat('[') && starts_brackets(line) {
                    let level = level(line);
                    return self.brackets(line, level, Kind::Comment);
                }
                line.skip_to_end();
                Some(Kind::Comment)
            }
            quote @ ('"' | '\'') => self.quoted(line, quote),
            '[' if starts_brackets(line) => {
                let level = level(line);
                self.brackets(line, level, Kind::String)
            }
            c if is_digit(c) => {
                line.eat_while(|c| is_word(c) || matches!(c, '.' | '%'));
                Some(Kind::Number)
            }
            c if is_word(c) => {
                line.eat_while(|c| is_word(c) || matches!(c, '\\' | '-' | '.'));
                let word: Vec<u16> = line.current().encode_utf16().collect();
                let keywords = regex!(i concat!(
                    "^(?:and|break|elseif|false|nil|not|or|return|true|function|end|if|",
                    "then|else|do|while|repeat|until|for|in|local)$",
                ));
                // The dots stand for any character, as in the original.
                let builtins = regex!(i concat!(
                    "^(?:_G|_VERSION|assert|collectgarbage|dofile|error|getfenv|",
                    "getmetatable|ipairs|load|loadfile|loadstring|module|next|pairs|",
                    "pcall|print|rawequal|rawget|rawset|require|select|setfenv|",
                    "setmetatable|tonumber|tostring|type|unpack|xpcall|coroutine.create|",
                    "coroutine.resume|coroutine.running|coroutine.status|coroutine.wrap|",
                    "coroutine.yield|debug.debug|debug.getfenv|debug.gethook|",
                    "debug.getinfo|debug.getlocal|debug.getmetatable|debug.getregistry|",
                    "debug.getupvalue|debug.setfenv|debug.sethook|debug.setlocal|",
                    "debug.setmetatable|debug.setupvalue|debug.traceback|close|flush|",
                    "lines|read|seek|setvbuf|write|io.close|io.flush|io.input|io.lines|",
                    "io.open|io.output|io.popen|io.read|io.stderr|io.stdin|io.stdout|",
                    "io.tmpfile|io.type|io.write|math.abs|math.acos|math.asin|math.atan|",
                    "math.atan2|math.ceil|math.cos|math.cosh|math.deg|math.exp|",
                    "math.floor|math.fmod|math.frexp|math.huge|math.ldexp|math.log|",
                    "math.log10|math.max|math.min|math.modf|math.pi|math.pow|math.rad|",
                    "math.random|math.randomseed|math.sin|math.sinh|math.sqrt|math.tan|",
                    "math.tanh|os.clock|os.date|os.difftime|os.execute|os.exit|os.getenv|",
                    "os.remove|os.rename|os.setlocale|os.time|os.tmpname|package.cpath|",
                    "package.loaded|package.loaders|package.loadlib|package.path|",
                    "package.preload|package.seeall|string.byte|string.char|string.dump|",
                    "string.find|string.format|string.gmatch|string.gsub|string.len|",
                    "string.lower|string.match|string.rep|string.reverse|string.sub|",
                    "string.upper|table.concat|table.insert|table.maxn|table.remove|",
                    "table.sort)$",
                ));
                Some(if keywords.find(&word).is_some() {
                    Kind::Keyword
                } else if builtins.find(&word).is_some() {
                    Kind::Builtin
                } else {
                    Kind::Variable
                })
            }
            _ => None,
        }
    }

    fn brackets(&mut self, line: &mut Line, level: usize, kind: Kind) -> Option<Kind> {
        *self = Lua::Brackets { level, kind };
        let mut signs = None;
        while let Some(c) = line.next() {
            signs = match (signs, c) {
                (None, ']') => Some(0),
                (Some(signs), '=') => Some(signs + 1),
                (Some(signs), ']') if signs == level => {
                    *self = Lua::Normal;
                    break;
                }
                _ => None,
            };
        }
        Some(kind)
    }

    fn quoted(&mut self, line: &mut Line, quote: char) -> Option<Kind> {
        let mut is_escaped = false;
        while let Some(c) = line.next() {
            if c == quote && !is_escaped {
                break;
            }
            is_escaped = !is_escaped && c == '\\';
        }
        *self = if is_escaped {
            Lua::Quoted(quote)
        } else {
            Lua::Normal
        };
        Some(Kind::String)
    }
}
