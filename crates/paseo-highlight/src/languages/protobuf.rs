//! Protocol buffers, after CodeMirror's `protobuf` mode.

use crate::stream::{Kind, Line, Mode, regex};

#[derive(Default)]
pub struct Protobuf;

impl Mode for Protobuf {
    fn token(&mut self, line: &mut Line) -> Option<Kind> {
        if line.eat_space() {
            return None;
        }
        if line.eat_text("//") {
            line.skip_to_end();
            return Some(Kind::Comment);
        }
        let patterns = [
            (regex!("^[+-]?0x[0-9a-fA-F]+"), Kind::Number),
            (regex!(r"^[+-]?\d*\.\d+([EeDd][+-]?\d+)?"), Kind::Number),
            (regex!(r"^[+-]?\d+([EeDd][+-]?\d+)?"), Kind::Number),
            (regex!(r#"^"([^"]|(""))*""#), Kind::String),
            (regex!("^'([^']|(''))*'"), Kind::String),
            (
                regex!(i concat!(
                    "^((package)|(message)|(import)|(syntax)|(required)|(optional)|",
                    "(repeated)|(reserved)|(default)|(extensions)|(packed)|(bool)|(bytes)|",
                    "(double)|(enum)|(float)|(string)|(int32)|(int64)|(uint32)|(uint64)|",
                    "(sint32)|(sint64)|(fixed32)|(fixed64)|(sfixed32)|(sfixed64)|(option)|",
                    r"(service)|(rpc)|(returns))\b",
                )),
                Kind::Keyword,
            ),
            (
                regex!(r"^[_A-Za-z\xa1-\uffff][_A-Za-z0-9\xa1-\uffff]*"),
                Kind::Variable,
            ),
        ];
        let found = patterns
            .iter()
            .find(|(pattern, _)| line.eat_pattern(pattern));
        if found.is_none() {
            line.next();
        }
        found.map(|(_, kind)| *kind)
    }
}
