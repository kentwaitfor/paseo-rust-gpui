//! Reads the start of a JSON object, while the rest is still on its way.

use serde_json::{Deserializer, Map, Value};

pub struct Started {
    /// The members that are complete. A list or an object inside counts only once it is whole.
    pub members: Map<String, Value>,
    pub complete: bool,
}

/// `None` if the text does not start an object.
pub fn read(text: &str) -> Option<Started> {
    let mut rest = text.trim_start().strip_prefix('{')?;
    let mut members = Map::new();
    let started = |members, complete| Some(Started { members, complete });
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix('}') {
            return started(members, after.trim().is_empty());
        }
        let Some((Value::String(name), after)) = value(rest) else {
            return started(members, false);
        };
        let Some(after) = after.trim_start().strip_prefix(':') else {
            return started(members, false);
        };
        let Some((member, after)) = value(after) else {
            return started(members, false);
        };
        members.insert(name, member);
        rest = after.trim_start();
        match rest.strip_prefix(',') {
            Some(after) => rest = after,
            None if rest.starts_with('}') => {}
            None => return started(members, false),
        }
    }
}

/// A whole value and what follows it.
fn value(text: &str) -> Option<(Value, &str)> {
    let mut values = Deserializer::from_str(text).into_iter();
    let value = values.next()?.ok()?;
    Some((value, &text[values.byte_offset()..]))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_complete_members_count() {
        let read = |text| {
            let started = read(text).unwrap();
            (Value::from(started.members), started.complete)
        };
        assert_eq!(read("{"), (json!({}), false));
        assert_eq!(read(r#"{"a":"x"#), (json!({}), false));
        assert_eq!(read(r#"{"a":"x","b":[1,"#), (json!({ "a": "x" }), false));
        assert_eq!(read(r#"{"a":"x","b"#), (json!({ "a": "x" }), false));
        let whole = json!({ "a": "x", "b": [1, { "c": null }] });
        assert_eq!(read(&whole.to_string()), (whole, true));
        assert!(super::read("[1]").is_none());
    }
}
